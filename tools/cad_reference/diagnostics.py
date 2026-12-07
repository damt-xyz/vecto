#!/usr/bin/env python3
"""Full-precision causal diagnostic ledger for CAD reference evaluations.

Standard-library diagnostic companion to tools/cad_reference/grade.py.
It never modifies grading, tolerances, truth, or tracing; it calls the
existing grader functions unchanged and explains, at full floating-point
precision, why each truth line passes or fails strict two-anchor recovery,
which strokes or fills own source ink near each endpoint, and how declared
registration compares with rounded-viewport renderer registration.
"""

import argparse
import hashlib
import html
import json
import math
import os
import sys

if __package__ in (None, ""):
    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from cad_reference import pngio
from cad_reference.geometry import (
    ang_diff,
    angle_deg,
    arc_samples,
    chords_of,
    dist,
    line_samples,
    point_chords_distance,
    point_seg_distance,
    sample_segments,
    seg_is_finite_line,
)
from cad_reference.grade import (
    NOT_SCORED,
    TOLERANCES,
    _bbox,
    _end_errs,
    _line_cost,
    _overlap,
    bipartite,
    build_strokes,
    coverage,
    image_measures,
    score_case,
    tolerances_for,
    truth_items,
)
from cad_reference.registration import Registration, RegistrationError

SCHEMA_LEDGER = "vecto.cad-ref.diagnostic-ledger/1"


# ----------------------------------------------------------------------------- sign & orientation


def straightness_tolerance_mm(T):
    spec = TOLERANCES["two_anchor_straightness_mm"]
    return min(spec["cap"], T["endpoint"] / spec["endpoint_divisor"])


def orient_endpoints(a, b, p0, p3):
    """Orient recovered endpoints (p0, p3) to correspond to truth (a, b).

    Uses the exact pairing rule of grade._end_errs: chooses the pairing with
    the smaller Euclidean endpoint sum, preferring (p0->a, p3->b) on tie.
    Returns (pa, pb, reversed_flag).
    """
    if dist(a, p0) + dist(b, p3) <= dist(a, p3) + dist(b, p0):
        return p0, p3, False
    return p3, p0, True


def line_endpoint_deltas(a, b, p0, p3, reg):
    """Compute signed per-end along-axis and across-axis errors in mm and px.

    Sign conventions (y-down page frame):
      - Unit axis u = (b - a) / |b - a| points from truth end A to end B.
      - Left unit normal n = (-u_y, u_x) is +90 deg clockwise from u in y-down.
      - along_outward > 0 means the recovered endpoint extends OUTWARD past the
        truth endpoint (overshoot); along_outward < 0 means it stops SHORT
        inside the truth extent (undershoot).
        * At end A: along_outward = -(pa - a) . u
        * At end B: along_outward = +(pb - b) . u
      - across = (p_end - t_end) . n (signed perpendicular offset).
      - signed_length_error = |pb - pa| - |b - a| (positive = overshoot).
    """
    pa, pb, reversed_flag = orient_endpoints(a, b, p0, p3)
    truth_len = dist(a, b)
    rec_len = dist(pa, pb)
    if truth_len < 1e-12:
        raise ValueError("degenerate truth line with zero length")
    ux = (b[0] - a[0]) / truth_len
    uy = (b[1] - a[1]) / truth_len
    nx, ny = -uy, ux

    da_x, da_y = pa[0] - a[0], pa[1] - a[1]
    db_x, db_y = pb[0] - b[0], pb[1] - b[1]

    a_along_mm = -(da_x * ux + da_y * uy)
    a_across_mm = da_x * nx + da_y * ny
    a_eucl_mm = dist(a, pa)

    b_along_mm = db_x * ux + db_y * uy
    b_across_mm = db_x * nx + db_y * ny
    b_eucl_mm = dist(b, pb)

    signed_len_mm = rec_len - truth_len
    ang_err = ang_diff(angle_deg(a, b), angle_deg(pa, pb)) if rec_len >= 1e-12 else 0.0
    px_per_mm = 1.0 / reg.mm_per_px

    return {
        "reversed": reversed_flag,
        "truth_length_mm": truth_len,
        "recovered_length_mm": rec_len,
        "signed_length_error_mm": signed_len_mm,
        "signed_length_error_px": signed_len_mm * px_per_mm,
        "abs_length_error_mm": abs(signed_len_mm),
        "angle_error_deg": ang_err,
        "recovered_a_mm": [pa[0], pa[1]],
        "recovered_b_mm": [pb[0], pb[1]],
        "end_a": {
            "along_outward_mm": a_along_mm,
            "along_outward_px": a_along_mm * px_per_mm,
            "across_mm": a_across_mm,
            "across_px": a_across_mm * px_per_mm,
            "euclidean_mm": a_eucl_mm,
            "euclidean_px": a_eucl_mm * px_per_mm,
        },
        "end_b": {
            "along_outward_mm": b_along_mm,
            "along_outward_px": b_along_mm * px_per_mm,
            "across_mm": b_across_mm,
            "across_px": b_across_mm * px_per_mm,
            "euclidean_mm": b_eucl_mm,
            "euclidean_px": b_eucl_mm * px_per_mm,
        },
        "max_endpoint_error_mm": max(a_eucl_mm, b_eucl_mm),
        "max_endpoint_error_px": max(a_eucl_mm, b_eucl_mm) * px_per_mm,
        "endpoint_sum_mm": a_eucl_mm + b_eucl_mm,
    }


# ----------------------------------------------------------------------------- strict predicate explanation


def explain_strict_stroke(tl, stroke, T, straight_tol=None):
    """Evaluate strict two-anchor predicates on (tl, stroke) in exact grader order.

    Order matches grade.score_case (candidate filter) + grade._line_cost:
      1. segment_count       (stroke['seg_count'] == 1)
      2. straightness        (seg_is_finite_line(seg0, straight_tol))
      3. endpoint            (max(e1, e2) <= T['endpoint'])
      4. drawn_curve_extent  (max point_seg_distance(x, a, b) <= T['endpoint'])
      5. angle               (ang_diff <= T['angle'])
      6. length              (|len(p, q) - len(a, b)| <= T['length'])
    """
    if straight_tol is None:
        straight_tol = straightness_tolerance_mm(T)
    a, b = tl["a"], tl["b"]
    seg_count = stroke["seg_count"]
    seg0 = stroke["segments"][0]
    p, q = seg0["p0"], stroke["segments"][-1]["p3"]

    # 1. segment_count
    p_seg_ok = seg_count == 1
    # 2. straightness (only meaningful on single segment; compute max control dev on seg0)
    chord_len0 = dist(seg0["p0"], seg0["p3"])
    ctrl_dev = (
        max(point_seg_distance(seg0["p1"], seg0["p0"], seg0["p3"]),
            point_seg_distance(seg0["p2"], seg0["p0"], seg0["p3"]))
        if chord_len0 >= 1e-9 else float("inf")
    )
    p_straight_ok = p_seg_ok and seg_is_finite_line(seg0, straight_tol)

    # 3. endpoint (computed on outer chord p..q so multi-seg strokes also get informative metrics)
    e1, e2 = _end_errs(a, b, p, q)
    max_ep = max(e1, e2)
    p_ep_ok = max_ep <= T["endpoint"]

    # 4. drawn_curve_extent
    max_curve_dev = max(point_seg_distance(x, a, b) for x in stroke["points"])
    p_curve_ok = max_curve_dev <= T["endpoint"]

    # 5. angle
    ang_err = ang_diff(angle_deg(a, b), angle_deg(p, q)) if dist(p, q) >= 1e-12 else 180.0
    p_ang_ok = ang_err <= T["angle"]

    # 6. length
    signed_len_err = dist(p, q) - dist(a, b)
    abs_len_err = abs(signed_len_err)
    p_len_ok = abs_len_err <= T["length"]

    predicates = [
        {"name": "segment_count", "passed": p_seg_ok, "observed": seg_count, "limit": 1},
        {
            "name": "straightness",
            "passed": p_straight_ok,
            "observed": ctrl_dev if math.isfinite(ctrl_dev) else None,
            "limit": straight_tol,
        },
        {"name": "endpoint", "passed": p_ep_ok, "observed": max_ep, "limit": T["endpoint"]},
        {
            "name": "drawn_curve_extent",
            "passed": p_curve_ok,
            "observed": max_curve_dev,
            "limit": T["endpoint"],
        },
        {"name": "angle", "passed": p_ang_ok, "observed": ang_err, "limit": T["angle"]},
        {
            "name": "length",
            "passed": p_len_ok,
            "observed": abs_len_err,
            "signed_observed": signed_len_err,
            "limit": T["length"],
        },
    ]
    failed = [pr["name"] for pr in predicates if not pr["passed"]]
    first_fail = failed[0] if failed else None
    cost = _line_cost(tl, stroke, T) if (p_seg_ok and p_straight_ok) else None
    return {
        "stroke_index": stroke["index"],
        "segment_count": seg_count,
        "passed_all_strict_predicates": first_fail is None,
        "grader_line_cost_mm": cost,
        "first_failed_predicate": first_fail,
        "all_failed_predicates": failed,
        "predicates": predicates,
    }


def select_lead_nearest_stroke(tl, two_anchor_strokes):
    """Lead diagnostic rule: nearest single-segment finite straight stroke by endpoint-sum."""
    if not two_anchor_strokes:
        return None, None
    a, b = tl["a"], tl["b"]
    best = None
    for s in two_anchor_strokes:
        seg = s["segments"][0]
        e1, e2 = _end_errs(a, b, seg["p0"], seg["p3"])
        key = (e1 + e2, s["index"])
        if best is None or key < best[0]:
            best = (key, s, e1 + e2)
    return best[1], best[2]


# ----------------------------------------------------------------------------- local truth roles


def _point_in_box(pt, box, eps=1e-3):
    x0, y0, x1, y1 = box
    lo_x, hi_x = min(x0, x1), max(x0, x1)
    lo_y, hi_y = min(y0, y1), max(y0, y1)
    strictly_inside = (lo_x + eps < pt[0] < hi_x - eps) and (lo_y + eps < pt[1] < hi_y - eps)
    on_box = (lo_x - eps <= pt[0] <= hi_x + eps) and (lo_y - eps <= pt[1] <= hi_y + eps)
    return strictly_inside, on_box and not strictly_inside


def _arc_endpoint_and_tangent(ta):
    cx, cy = ta["center"]
    r = ta["r_mm"]
    a0 = math.radians(ta["start_deg"])
    a1 = math.radians(ta["start_deg"] + ta["sweep_deg"])
    p0 = (cx + r * math.cos(a0), cy + r * math.sin(a0))
    p1 = (cx + r * math.cos(a1), cy + r * math.sin(a1))
    # tangent angle mod 180 is perpendicular to radius angle
    t0 = (ta["start_deg"] + 90.0) % 180.0
    t1 = (ta["start_deg"] + ta["sweep_deg"] + 90.0) % 180.0
    return (p0, t0), (p1, t1)


def _seg_strict_crossing(a, b, c, d, eps=1e-3):
    """Return intersection point if segments ab and cd cross strictly inside both."""
    rx, ry = b[0] - a[0], b[1] - a[1]
    sx, sy = d[0] - c[0], d[1] - c[1]
    denom = rx * sy - ry * sx
    if abs(denom) < 1e-12:
        return None
    qpx, qpy = c[0] - a[0], c[1] - a[1]
    t = (qpx * sy - qpy * sx) / denom
    u = (qpx * ry - qpy * rx) / denom
    la, lc = dist(a, b), dist(c, d)
    if eps / max(la, 1e-9) < t < 1.0 - eps / max(la, 1e-9) and eps / max(lc, 1e-9) < u < 1.0 - eps / max(lc, 1e-9):
        return (a[0] + t * rx, a[1] + t * ry)
    return None


def classify_truth_line_context(tl, t_lines, t_circles, t_arcs, solid_zones, eps=1e-3):
    """Infer geometric local roles of end A, end B, and interior interactions from truth."""
    a, b = tl["a"], tl["b"]
    ang = angle_deg(a, b)
    length = dist(a, b)

    def classify_end(pt):
        # 1. Inside or on boundary of a solid zone
        for z in solid_zones:
            inside, on_border = _point_in_box(pt, z["box_mm"], eps)
            if inside:
                return {"role": "inside_solid", "targets": [z["id"]], "detail": f"strictly inside {z['id']}"}
            if on_border:
                return {"role": "solid_attachment", "targets": [z["id"]], "detail": f"on boundary of {z['id']}"}

        # 2. Arc tangent join
        for ta in t_arcs:
            for end_pt, tan_deg in _arc_endpoint_and_tangent(ta):
                if dist(pt, end_pt) <= eps and ang_diff(ang, tan_deg) <= 2.0:
                    return {
                        "role": "arc_tangent",
                        "targets": [ta["id"]],
                        "arc_radius_mm": ta["r_mm"],
                        "detail": f"tangent to {ta['id']} (r={ta['r_mm']} mm)",
                    }

        # 3. Circle contact (hatch stop or leader/detail contact)
        for tc in t_circles:
            if abs(dist(pt, tc["center"]) - tc["r_mm"]) <= eps:
                rad_deg = math.degrees(math.atan2(pt[1] - tc["center"][1], pt[0] - tc["center"][0])) % 180.0
                tan_deg = (rad_deg + 90.0) % 180.0
                inc_deg = ang_diff(ang, tan_deg)
                role = "hatch_circle_end" if tl["role"] == "hatch" else "circle_attachment"
                return {
                    "role": role,
                    "targets": [tc["id"]],
                    "circle_radius_mm": tc["r_mm"],
                    "incidence_angle_deg": round(inc_deg, 4),
                    "detail": f"meets {tc['id']} at {inc_deg:.2f} deg to tangent",
                }

        # 4. Meeting other truth lines: endpoint (L / shoulder_L) or interior (T / hatch_wall_end)
        endpoint_peers = []
        interior_hosts = []
        for other in t_lines:
            if other["id"] == tl["id"]:
                continue
            oa, ob = other["a"], other["b"]
            if dist(pt, oa) <= eps or dist(pt, ob) <= eps:
                endpoint_peers.append(other)
            elif point_seg_distance(pt, oa, ob) <= eps:
                interior_hosts.append(other)

        if interior_hosts and not endpoint_peers:
            host_ids = [o["id"] for o in interior_hosts]
            role = "hatch_wall_end" if tl["role"] == "hatch" else ("X_end" if len(interior_hosts) > 1 else "T_junction")
            return {
                "role": role,
                "targets": host_ids,
                "detail": f"terminates on interior of {', '.join(host_ids)}",
            }

        if endpoint_peers:
            peer_ids = [o["id"] for o in endpoint_peers]
            is_short_step = length <= 3.5 * tl["width_mm"] or any(
                dist(o["a"], o["b"]) <= 3.5 * o["width_mm"] for o in endpoint_peers
            )
            role = "shoulder_L" if is_short_step else ("L_corner" if not interior_hosts else "T_corner")
            return {
                "role": role,
                "targets": peer_ids + [o["id"] for o in interior_hosts],
                "detail": f"meets {', '.join(peer_ids)}",
            }

        return {"role": "free_end", "targets": [], "detail": "free endpoint"}

    # Interior interactions strictly inside (a, b)
    crossings = []
    t_stems = []
    for other in t_lines:
        if other["id"] == tl["id"]:
            continue
        oa, ob = other["a"], other["b"]
        xpt = _seg_strict_crossing(a, b, oa, ob, eps)
        if xpt is not None:
            crossings.append({"entity_id": other["id"], "point_mm": [xpt[0], xpt[1]]})
            continue
        for ep_name, opt in (("a", oa), ("b", ob)):
            if dist(opt, a) > eps and dist(opt, b) > eps and point_seg_distance(opt, a, b) <= eps:
                t_stems.append({"entity_id": other["id"], "end": ep_name, "point_mm": [opt[0], opt[1]]})

    return {
        "end_a": classify_end(a),
        "end_b": classify_end(b),
        "interior_crossings": crossings,
        "interior_t_stems": t_stems,
    }


# ----------------------------------------------------------------------------- paint & ink ownership


class PaintPlanes:
    """Cached binary ink planes (opaque luminance < 128 via pngio.read_ink_plane)."""

    @staticmethod
    def _opaque_ink(ink_bytes, opaque_bytes):
        n = len(ink_bytes)
        if n == 0:
            return b""
        return (int.from_bytes(ink_bytes, "big") & int.from_bytes(opaque_bytes, "big")).to_bytes(n, "big")

    def __init__(self, input_png, recovered_png, recovered_strokes_png=None):
        self.w, self.h, in_ink, in_op = pngio.read_ink_plane(input_png)
        self.in_ink = self._opaque_ink(in_ink, in_op)
        w2, h2, rec_ink, rec_op = pngio.read_ink_plane(recovered_png)
        if (w2, h2) != (self.w, self.h):
            raise ValueError(f"recovered_png size {w2}x{h2} != input_png size {self.w}x{self.h}")
        self.rec_ink = self._opaque_ink(rec_ink, rec_op)
        self.str_ink = None
        if recovered_strokes_png and os.path.exists(recovered_strokes_png):
            w3, h3, str_ink, str_op = pngio.read_ink_plane(recovered_strokes_png)
            if (w3, h3) == (self.w, self.h):
                self.str_ink = self._opaque_ink(str_ink, str_op)
        self.image_summary = image_measures(input_png, recovered_png)
        self._full_paint = None

    def _is_within_2px_of_source(self, x, y):
        w, h, ink = self.w, self.h, self.in_ink
        y0, y1 = max(0, y - 2), min(h - 1, y + 2)
        x0, x1 = max(0, x - 2), min(w - 1, x + 2)
        for yy in range(y0, y1 + 1):
            row = yy * w
            for xx in range(x0, x1 + 1):
                if ink[row + xx]:
                    return True
        return False

    def full_paint_summary(self):
        if self._full_paint is not None:
            return self._full_paint
        w, h = self.w, self.h
        in_ink, rec_ink, str_ink = self.in_ink, self.rec_ink, self.str_ink
        source_px = accepted_px = stroke_px = fill_px = lost_px = extra_px = extra_gt2_px = 0
        for y in range(h):
            row = y * w
            for x in range(w):
                i = row + x
                a = in_ink[i] != 0
                b = rec_ink[i] != 0
                if a:
                    source_px += 1
                    if b:
                        accepted_px += 1
                        if str_ink is not None:
                            if str_ink[i] != 0:
                                stroke_px += 1
                            else:
                                fill_px += 1
                    else:
                        lost_px += 1
                elif b:
                    extra_px += 1
                    if not self._is_within_2px_of_source(x, y):
                        extra_gt2_px += 1
        self._full_paint = {
            "source_ink_px": source_px,
            "accepted_paint_px": accepted_px,
            "stroke_owned_source_ink_px": stroke_px if str_ink is not None else None,
            "fill_owned_source_ink_px": fill_px if str_ink is not None else None,
            "lost_source_ink_px": lost_px,
            "extra_paint_px": extra_px,
            "extra_paint_beyond_2px": extra_gt2_px,
        }
        return self._full_paint

    def window_paint(self, center_px, radius_px):
        cx, cy = center_px
        x0 = max(0, int(math.floor(cx - radius_px)))
        x1 = min(self.w - 1, int(math.ceil(cx + radius_px)))
        y0 = max(0, int(math.floor(cy - radius_px)))
        y1 = min(self.h - 1, int(math.ceil(cy + radius_px)))
        in_ink, rec_ink, str_ink = self.in_ink, self.rec_ink, self.str_ink
        w = self.w
        source_px = accepted_px = stroke_px = fill_px = lost_px = extra_px = extra_gt2_px = 0
        for y in range(y0, y1 + 1):
            row = y * w
            for x in range(x0, x1 + 1):
                i = row + x
                a = in_ink[i] != 0
                b = rec_ink[i] != 0
                if a:
                    source_px += 1
                    if b:
                        accepted_px += 1
                        if str_ink is not None:
                            if str_ink[i] != 0:
                                stroke_px += 1
                            else:
                                fill_px += 1
                    else:
                        lost_px += 1
                elif b:
                    extra_px += 1
                    if not self._is_within_2px_of_source(x, y):
                        extra_gt2_px += 1
        return {
            "window_px": [x0, y0, x1, y1],
            "source_ink_px": source_px,
            "accepted_paint_px": accepted_px,
            "stroke_owned_source_ink_px": stroke_px if str_ink is not None else None,
            "fill_owned_source_ink_px": fill_px if str_ink is not None else None,
            "lost_source_ink_px": lost_px,
            "extra_paint_px": extra_px,
            "extra_paint_beyond_2px": extra_gt2_px,
        }


def _ink_fill_loops(geo, reg):
    """Return dark (non-paper) filled region loops in page mm."""
    pal = geo.get("palette", [])
    ink_indices = None
    if pal:
        ink_indices = {
            i for i, c in enumerate(pal)
            if (0.299 * c["r"] + 0.587 * c["g"] + 0.114 * c["b"]) < 128.0
        }
    loops = []
    for ri, r in enumerate(geo.get("regions", [])):
        if ink_indices is not None and r.get("palette_index") not in ink_indices:
            continue
        for li, lp in enumerate(r.get("loops", [])):
            if not lp.get("segments"):
                continue
            pts = sample_segments([reg.seg_to_mm(sg) for sg in lp["segments"]], 8)
            loops.append({
                "region_index": ri,
                "loop_index": li,
                "area_px": r.get("area"),
                "chords": chords_of(pts),
                "bbox": _bbox(pts),
            })
    return loops


def measure_end_ownership(pt_mm, width_mm, strokes, ink_loops, T, reg, paint_planes=None):
    """Identify which strokes and dark fills own source ink near endpoint pt_mm."""
    search_r = max(width_mm, T["endpoint"])
    near_strokes = []
    for s in strokes:
        bb = s["bbox"]
        if not (bb[0] - search_r <= pt_mm[0] <= bb[2] + search_r and bb[1] - search_r <= pt_mm[1] <= bb[3] + search_r):
            continue
        d = point_chords_distance(pt_mm, s["chords"])
        if d <= search_r:
            near_strokes.append({
                "stroke_index": s["index"],
                "dist_mm": round(d, 5),
                "seg_count": s["seg_count"],
                "closed": s["closed"],
                "width_mm": round(s["width_mm"], 5),
            })
    near_strokes.sort(key=lambda x: (x["dist_mm"], x["stroke_index"]))

    near_fills = []
    for lp in ink_loops:
        bb = lp["bbox"]
        if not (bb[0] - search_r <= pt_mm[0] <= bb[2] + search_r and bb[1] - search_r <= pt_mm[1] <= bb[3] + search_r):
            continue
        d = point_chords_distance(pt_mm, lp["chords"])
        if d <= search_r:
            near_fills.append({"region_index": lp["region_index"], "dist_mm": round(d, 5), "area_px": lp["area_px"]})
    near_fills.sort(key=lambda x: (x["dist_mm"], x["region_index"]))

    paint = None
    if paint_planes is not None:
        win_r_mm = max(1.0, 2.0 * width_mm)
        paint = paint_planes.window_paint(reg.to_px(pt_mm), win_r_mm / reg.mm_per_px)
        paint["window_radius_mm"] = round(win_r_mm, 4)

    has_stroke = len(near_strokes) > 0
    has_fill = len(near_fills) > 0
    if paint is not None and paint["fill_owned_source_ink_px"] is not None:
        s_px = paint["stroke_owned_source_ink_px"]
        f_px = paint["fill_owned_source_ink_px"]
        if s_px > 0 and f_px > 0:
            owner_summary = "stroke+fill"
        elif s_px > 0:
            owner_summary = "stroke_only"
        elif f_px > 0:
            owner_summary = "fill_only"
        else:
            owner_summary = "none"
    else:
        if has_stroke and has_fill:
            owner_summary = "stroke+fill"
        elif has_stroke:
            owner_summary = "stroke_only"
        elif has_fill:
            owner_summary = "fill_only"
        else:
            owner_summary = "none"

    return {
        "owner_summary": owner_summary,
        "nearby_strokes": near_strokes,
        "nearby_ink_fill_count": len(near_fills),
        "nearest_ink_fill": near_fills[0] if near_fills else None,
        "paint": paint,
    }


# ----------------------------------------------------------------------------- causal classification


def classify_line_cause(row):
    """Assign a transparent, geometry-derived causal class to one ledger row."""
    form = row["form"]
    if form == "two_anchor":
        return "strict_pass"
    if form == "filled_silhouette_only":
        return "filled_silhouette_short_wall"
    if form == "partial":
        roles = {row["end_roles"]["end_a"]["role"], row["end_roles"]["end_b"]["role"]}
        if "inside_solid" in roles and row["interior_interactions"]["crossings"]:
            return "partial_solid_buried_and_crossing_stub"
        return "partial_stroke_coverage"
    if form == "missing":
        return "missing_stroke"

    # present_not_two_anchor
    first_fail = row["first_failed_predicate"]
    if first_fail == "bipartite_unmatched":
        return "bipartite_unmatched"
    if first_fail == "segment_count":
        return "multi_segment_short_shoulder"
    if first_fail == "straightness":
        return "non_straight_single_segment"
    if first_fail == "angle":
        return "short_step_angle_drift"

    deltas = row["deltas"]
    ra = row["end_roles"]["end_a"]["role"]
    rb = row["end_roles"]["end_b"]["role"]
    a_out = deltas["end_a"]["along_outward_mm"]
    b_out = deltas["end_b"]["along_outward_mm"]
    dlen = deltas["signed_length_error_mm"]

    # Dominant failing end (by Euclidean error)
    dom_role = ra if deltas["end_a"]["euclidean_mm"] >= deltas["end_b"]["euclidean_mm"] else rb
    dom_out = a_out if deltas["end_a"]["euclidean_mm"] >= deltas["end_b"]["euclidean_mm"] else b_out

    if (ra == "arc_tangent" and a_out > 0.2) or (rb == "arc_tangent" and b_out > 0.2):
        if dlen > 0 or (dom_role == "arc_tangent" and dom_out > 0):
            return "arc_tangent_overshoot"

    if first_fail == "length" and dlen < 0 and ra in ("L_corner", "shoulder_L") and rb in ("L_corner", "shoulder_L"):
        return "butt_corner_pullback_length"

    if dom_role == "solid_attachment" and dom_out > 0:
        return "solid_attachment_overshoot"

    if dom_role in ("hatch_circle_end", "circle_attachment") and dom_out < 0:
        return "oblique_circle_termination_undershoot"

    if dom_out > 0:
        return "other_endpoint_overshoot"
    return "solid_or_junction_undershoot"


# ----------------------------------------------------------------------------- registration verification


def _extract_manifest_renderer(manifest_renderer, default_w, default_h):
    """Extract normalized renderer metadata from a case manifest, or None if missing/incomplete."""
    if not isinstance(manifest_renderer, dict):
        return None
    raw_tool = manifest_renderer.get("tool") or manifest_renderer.get("name")
    raw_ver = manifest_renderer.get("version")
    if not isinstance(raw_tool, str) or not raw_tool.strip():
        return None
    if raw_ver is None or not str(raw_ver).strip():
        return None
    return {
        "tool": raw_tool.strip().lower(),
        "version": str(raw_ver).strip(),
        "output_width": manifest_renderer.get("output_width", default_w),
        "output_height": manifest_renderer.get("output_height", default_h),
    }


def verify_renderer_registration(truth, case_manifest, input_png=None, reference_svg=None, reg_used=None):
    """Compare declared registration with manifest-backed or hypothetical rounded-viewport registration."""
    page_w = float(truth["page"]["width_mm"])
    page_h = float(truth["page"]["height_mm"])
    dpi = float(case_manifest["dpi"])
    img_info = case_manifest.get("image", {})
    W = int(img_info["width_px"])
    H = int(img_info["height_px"])

    reg_decl = Registration(dpi / 25.4, dpi / 25.4, 0.0, 0.0, method="declared")
    reg_used = reg_used or reg_decl
    manifest_renderer = case_manifest.get("renderer")
    out = {
        "used": {
            "method": reg_used.method,
            "px_per_mm_x": reg_used.sx,
            "px_per_mm_y": reg_used.sy,
            "mm_per_px": reg_used.mm_per_px,
            "offset_px": [reg_used.ox, reg_used.oy],
            "page_mm": [page_w, page_h],
            "pixel_size": [W, H],
        },
        "declared_nominal": {
            "method": "declared",
            "formula": "px = mm * dpi / 25.4",
            "dpi": dpi,
            "px_per_mm": reg_decl.sx,
            "mm_per_px": reg_decl.mm_per_px,
            "offset_px": [0.0, 0.0],
        },
        "manifest_renderer": manifest_renderer,
    }

    renderer_spec = _extract_manifest_renderer(manifest_renderer, W, H)
    reg_meet = None
    unverified_reason = None
    if renderer_spec is not None and reference_svg and os.path.exists(reference_svg):
        case_meet = {
            "case_id": case_manifest.get("case_id"),
            "dpi": dpi,
            "page_mm": [page_w, page_h],
            "pixel_size": [W, H],
            "mm_per_px": 25.4 / dpi,
            "transform": "px = mm * dpi / 25.4",
            "renderer": renderer_spec,
        }
        try:
            reg_meet = Registration.from_case(case_meet, reference_svg=reference_svg)
            max_disagree_px = reg_meet.record.get("nominal_dpi_max_disagreement_px")
            out["rounded_viewport_meet"] = {
                "method": reg_meet.method,
                "renderer_verified": bool(reg_meet.record.get("renderer_verified", False)),
                "hypothetical": False,
                "renderer": renderer_spec,
                "px_per_mm": reg_meet.sx,
                "mm_per_px": reg_meet.mm_per_px,
                "offset_px": [reg_meet.ox, reg_meet.oy],
                "max_disagreement_vs_declared_px": max_disagree_px,
                "max_disagreement_vs_declared_mm": (
                    max_disagree_px * reg_decl.mm_per_px if max_disagree_px is not None else None
                ),
            }
        except RegistrationError as exc:
            unverified_reason = f"renderer metadata not verified by registration contract: {exc}"
    elif renderer_spec is None:
        unverified_reason = (
            "case manifest does not specify renderer tool and version; "
            "rounded-viewport meet alternative is hypothetical and unverified"
        )
    else:
        unverified_reason = (
            "reference SVG not available to verify viewport; "
            "rounded-viewport meet alternative is hypothetical and unverified"
        )

    if reg_meet is None:
        meet = min(W / page_w, H / page_h)
        mox, moy = (W - page_w * meet) / 2.0, (H - page_h * meet) / 2.0
        reg_meet = Registration(meet, meet, mox, moy, method="hypothetical_rounded_viewport_meet")
        nominal = dpi / 25.4
        max_disagree_px = max(
            *(abs(x * (meet - nominal) + mox) for x in (0.0, page_w)),
            *(abs(y * (meet - nominal) + moy) for y in (0.0, page_h)),
        )
        out["rounded_viewport_meet"] = {
            "method": "hypothetical_rounded_viewport_meet",
            "renderer_verified": False,
            "hypothetical": True,
            "renderer": manifest_renderer,
            "unverified_reason": unverified_reason,
            "px_per_mm": reg_meet.sx,
            "mm_per_px": reg_meet.mm_per_px,
            "offset_px": [reg_meet.ox, reg_meet.oy],
            "max_disagreement_vs_declared_px": max_disagree_px,
            "max_disagreement_vs_declared_mm": max_disagree_px * reg_decl.mm_per_px,
        }

    if input_png and os.path.exists(input_png):
        w, h, rgba = pngio.read_png(input_png)
        t_lines, _, _, _ = truth_items(truth)
        probes = []
        # Measure anti-aliased luminance centroids at midpoints of isolated H/V lines
        for tl in t_lines:
            a, b = tl["a"], tl["b"]
            if tl["role"] not in ("main_structure", "detail") or dist(a, b) < 10.0:
                continue
            is_h = abs(a[1] - b[1]) < 1e-6
            is_v = abs(a[0] - b[0]) < 1e-6
            if not (is_h or is_v):
                continue
            # Sample at 35% along segment (away from mid-line text/crossings)
            mx = a[0] + 0.35 * (b[0] - a[0])
            my = a[1] + 0.35 * (b[1] - a[1])
            rad = max(4, int(round(1.2 * tl["width_mm"] * reg_decl.sx)))
            num = den = 0.0
            if is_h:
                x = int(round(mx * reg_decl.sx))
                yc = int(round(my * reg_decl.sx))
                for y in range(max(0, yc - rad), min(h, yc + rad + 1)):
                    wt = 255 - rgba[(y * w + x) * 4]
                    num += (y + 0.5) * wt
                    den += wt
                if den <= 0:
                    continue
                actual = num / den
                pred_decl = my * reg_decl.sx
                pred_meet = my * reg_meet.sy + reg_meet.oy if reg_meet else None
                axis = "y"
            else:
                y = int(round(my * reg_decl.sx))
                xc = int(round(mx * reg_decl.sx))
                for x in range(max(0, xc - rad), min(w, xc + rad + 1)):
                    wt = 255 - rgba[(y * w + x) * 4]
                    num += (x + 0.5) * wt
                    den += wt
                if den <= 0:
                    continue
                actual = num / den
                pred_decl = mx * reg_decl.sx
                pred_meet = mx * reg_meet.sx + reg_meet.ox if reg_meet else None
                axis = "x"
            probes.append({
                "id": tl["id"],
                "axis": axis,
                "actual_centroid_px": round(actual, 4),
                "declared_px": round(pred_decl, 4),
                "declared_err_px": round(actual - pred_decl, 4),
                "meet_px": round(pred_meet, 4) if pred_meet is not None else None,
                "meet_err_px": round(actual - pred_meet, 4) if pred_meet is not None else None,
            })
        out["pixel_centroid_probes"] = probes

    return out


# ----------------------------------------------------------------------------- full ledger builder


def build_line_ledger(
    truth,
    geo,
    case,
    reg=None,
    dxf_text=None,
    input_png=None,
    recovered_png=None,
    recovered_strokes_png=None,
    case_manifest=None,
    reference_svg=None,
):
    """Build the full-precision line-by-line causal ledger for one case.

    Calls grade.score_case unchanged and attaches full-precision diagnostics
    per truth line, preserving exact count parity with score_case.
    """
    reg = reg or Registration.from_case(case, reference_svg=reference_svg)
    grade_res = score_case(
        truth,
        geo,
        case,
        reg=reg,
        dxf_text=dxf_text,
        input_png=input_png,
        recovered_png=recovered_png,
    )
    T = tolerances_for(reg.mm_per_px)
    straight_tol = straightness_tolerance_mm(T)
    t_lines, t_circles, t_arcs, zones = truth_items(truth)
    solid_zones = [z for z in zones if z["kind"] == "solid"]
    strokes, _loops = build_strokes(geo, reg)
    strokes_by_index = {s["index"]: s for s in strokes}
    ink_loops = _ink_fill_loops(geo, reg)

    # Reconstruct exact grader candidate pool & bipartite match using grader functions
    two = [
        s for s in strokes
        if s["seg_count"] == 1 and seg_is_finite_line(s["segments"][0], straight_tol)
    ]
    cands = []
    for ti, tl in enumerate(t_lines):
        for ci, s in enumerate(two):
            c = _line_cost(tl, s, T)
            if c is not None:
                cands.append((ti, ci, c))
    match = bipartite(cands)
    stroke_owner = {two[ci]["index"]: t_lines[ti]["id"] for ti, ci in match.items()}

    paint_planes = None
    if input_png and recovered_png and os.path.exists(input_png) and os.path.exists(recovered_png):
        paint_planes = PaintPlanes(input_png, recovered_png, recovered_strokes_png)

    ep = T["endpoint"]
    rows = []
    for ti, (tl, grow) in enumerate(zip(t_lines, grade_res["lines"])):
        a, b = tl["a"], tl["b"]
        smp = line_samples(a, b)
        bb = _bbox(smp, ep)
        per = [
            (coverage(smp, [(s["bbox"], s["chords"])], ep, bb), s)
            for s in strokes
            if _overlap(s["bbox"], bb)
        ]
        per_nonzero = sorted(
            [(cov, s) for cov, s in per if cov > 0.0],
            key=lambda x: (-x[0], x[1]["index"]),
        )
        best_cov, best_s = max(per, key=lambda x: x[0], default=(0.0, None))
        paired_s = two[match[ti]] if ti in match else None

        eligible = []
        for t_idx, ci, cost in sorted((x for x in cands if x[0] == ti), key=lambda x: (x[2], two[x[1]]["index"])):
            s = two[ci]
            eligible.append({
                "stroke_index": s["index"],
                "cost_mm": cost,
                "assigned_truth_id": stroke_owner.get(s["index"]),
            })

        lead_s, lead_sum = select_lead_nearest_stroke(tl, two)
        lead_explain = explain_strict_stroke(tl, lead_s, T, straight_tol) if lead_s is not None else None
        lead_deltas = (
            line_endpoint_deltas(a, b, lead_s["segments"][0]["p0"], lead_s["segments"][-1]["p3"], reg)
            if lead_s is not None else None
        )

        # Select primary inspected stroke without conflating grader pairing and lead rule
        if paired_s is not None:
            inspected_s = paired_s
            inspected_source = "grader_paired"
        elif eligible:
            inspected_s = strokes_by_index[eligible[0]["stroke_index"]]
            inspected_source = "bipartite_displaced_candidate"
        elif grow["form"] in ("present_not_two_anchor", "partial") and best_s is not None:
            inspected_s = best_s
            inspected_source = "grader_best_covering"
        else:
            inspected_s = None
            inspected_source = "none_recovered"

        if inspected_s is not None:
            strict_info = explain_strict_stroke(tl, inspected_s, T, straight_tol)
            deltas = line_endpoint_deltas(
                a, b, inspected_s["segments"][0]["p0"], inspected_s["segments"][-1]["p3"], reg
            )
            seg_count = inspected_s["seg_count"]
            w_mm = inspected_s["width_mm"]
            signed_w_err = w_mm - tl["width_mm"]
            width_info = {
                "truth_width_mm": tl["width_mm"],
                "recovered_width_mm": w_mm,
                "recovered_width_px": w_mm / reg.mm_per_px,
                "signed_width_error_mm": signed_w_err,
                "abs_width_error_mm": abs(signed_w_err),
                "width_correct": abs(signed_w_err) <= T["width"],
            }
            if paired_s is None and eligible:
                first_fail = "bipartite_unmatched"
                all_fails = ["bipartite_unmatched"]
            else:
                first_fail = strict_info["first_failed_predicate"]
                all_fails = strict_info["all_failed_predicates"]
        else:
            strict_info = None
            deltas = None
            seg_count = None
            width_info = {
                "truth_width_mm": tl["width_mm"],
                "recovered_width_mm": None,
                "recovered_width_px": None,
                "signed_width_error_mm": None,
                "abs_width_error_mm": None,
                "width_correct": False,
            }
            first_fail = grow["form"]
            all_fails = [grow["form"]]

        context = classify_truth_line_context(tl, t_lines, t_circles, t_arcs, solid_zones)
        own_a = measure_end_ownership(a, tl["width_mm"], strokes, ink_loops, T, reg, paint_planes)
        own_b = measure_end_ownership(b, tl["width_mm"], strokes, ink_loops, T, reg, paint_planes)

        row = {
            "id": tl["id"],
            "role": tl["role"],
            "a_mm": [a[0], a[1]],
            "b_mm": [b[0], b[1]],
            "truth_length_mm": dist(a, b),
            "truth_angle_deg": angle_deg(a, b),
            "truth_width_mm": tl["width_mm"],
            "form": grow["form"],
            "geometry_present": grow["geometry_present"],
            "two_anchor": grow["two_anchor"],
            "stroke_coverage": grow["stroke_coverage"],
            "best_single_stroke_coverage": grow["best_single_stroke_coverage"],
            "fill_coverage": grow.get("fill_coverage"),
            "grader_paired_stroke_index": paired_s["index"] if paired_s is not None else None,
            "grader_best_covering_stroke_index": best_s["index"] if best_s is not None else None,
            "grader_covering_strokes": [
                {"stroke_index": s["index"], "coverage": round(cov, 4), "seg_count": s["seg_count"]}
                for cov, s in per_nonzero
            ],
            "eligible_strict_candidates": eligible,
            "ambiguous_strict_candidates": len(eligible) > 1 or any(
                e["assigned_truth_id"] not in (None, tl["id"]) for e in eligible
            ),
            "lead_nearest_single_stroke_index": lead_s["index"] if lead_s is not None else None,
            "lead_nearest_single_endpoint_sum_mm": lead_sum,
            "lead_nearest_single_deltas": lead_deltas,
            "lead_nearest_single_strict": lead_explain,
            "inspected_stroke_index": inspected_s["index"] if inspected_s is not None else None,
            "inspected_stroke_source": inspected_source,
            "segment_count": seg_count,
            "deltas": deltas,
            "width": width_info,
            "strict_predicates": strict_info,
            "first_failed_predicate": first_fail,
            "all_failed_predicates": all_fails,
            "end_roles": {"end_a": context["end_a"], "end_b": context["end_b"]},
            "interior_interactions": {
                "crossings": context["interior_crossings"],
                "t_stems": context["interior_t_stems"],
            },
            "end_ownership": {"end_a": own_a, "end_b": own_b},
        }
        row["causal_class"] = classify_line_cause(row)
        rows.append(row)

    class_counts = {}
    first_fail_counts = {}
    for r in rows:
        class_counts[r["causal_class"]] = class_counts.get(r["causal_class"], 0) + 1
        ff = r["first_failed_predicate"] or "pass"
        first_fail_counts[ff] = first_fail_counts.get(ff, 0) + 1

    reg_report = (
        verify_renderer_registration(truth, case_manifest, input_png, reference_svg, reg)
        if case_manifest is not None
        else {
            "used": {
                "method": reg.method,
                "px_per_mm_x": reg.sx,
                "px_per_mm_y": reg.sy,
                "mm_per_px": reg.mm_per_px,
                "offset_px": [reg.ox, reg.oy],
                "record": reg.record,
            }
        }
    )

    return {
        "schema": SCHEMA_LEDGER,
        "case_id": case.get("case_id"),
        "scene_id": truth.get("scene_id"),
        "dpi": case.get("dpi"),
        "registration": reg_report,
        "tolerances_version": grade_res["tolerances_version"],
        "tolerances_mm": T,
        "straightness_tolerance_mm": straight_tol,
        "grade_metrics": grade_res["metrics"],
        "grade_counts": grade_res["counts"],
        "paint_summary": paint_planes.full_paint_summary() if paint_planes is not None else None,
        "image_measures": grade_res["image"],
        "causal_class_counts": class_counts,
        "first_failed_predicate_counts": first_fail_counts,
        "lines": rows,
        "circles": grade_res["circles"],
        "arcs": grade_res["arcs"],
        "connections": grade_res["connections"],
        "merges": grade_res["merges"],
        "unsupported_strokes": grade_res["unsupported_strokes"],
        "not_scored": NOT_SCORED,
    }


# ----------------------------------------------------------------------------- lead diagnostic comparison


def compare_lead_diagnostic(ledger, lead_diag):
    """Compare each row of LEAD-CAD-GAP-DIAGNOSTIC at full precision.

    Reports two separate outcomes per row:
      1. Whether the lead's nearest-single-stroke rule reproduced (stroke index,
         endpoint/length/angle figures, and failed basic checks compared against
         row["lead_nearest_single_deltas"] and row["lead_nearest_single_strict"]).
      2. Whether that lead-rule stroke agrees with the grader's best covering stroke.
    A disagreement with the grader does not turn a reproduced lead row into "refuted".
    """
    by_id = {r["id"]: r for r in ledger["lines"]}
    comparisons = []
    for lrow in lead_diag.get("rows", []):
        eid = lrow["id"]
        row = by_id.get(eid)
        if row is None:
            comparisons.append({
                "id": eid,
                "verdict": "missing_in_ledger",
                "lead_rule_reproduced": False,
                "agrees_with_grader_best_covering": None,
                "grader_pairing_verdict": "missing_in_ledger",
            })
            continue

        lead_idx = lrow.get("nearest_single_L_stroke_index")
        full_lead_idx = row["lead_nearest_single_stroke_index"]
        full_best_idx = row["grader_best_covering_stroke_index"]
        full_paired_idx = row["grader_paired_stroke_index"]
        inspected_idx = row["inspected_stroke_index"]
        has_recovered = inspected_idx is not None
        lead_deltas = row["lead_nearest_single_deltas"]
        lead_strict = row["lead_nearest_single_strict"]

        agrees_with_grader = (
            full_lead_idx is not None
            and full_best_idx is not None
            and full_lead_idx == full_best_idx
        )
        if full_lead_idx is None:
            grader_pairing_verdict = (
                "no_grader_covering_stroke" if full_best_idx is None else "no_lead_single_stroke"
            )
        elif full_best_idx is None:
            grader_pairing_verdict = "no_grader_covering_stroke"
        elif agrees_with_grader:
            grader_pairing_verdict = "agrees_with_grader_best_covering"
        else:
            grader_pairing_verdict = "differs_from_grader_best_covering"

        lead_eps_raw = lrow.get("endpoint_errors_mm")
        lead_len = lrow.get("signed_length_error_mm")
        lead_ang = lrow.get("angle_error_deg")
        lead_inputs_ok = (
            lead_idx is not None
            and isinstance(lead_eps_raw, (list, tuple))
            and len(lead_eps_raw) == 2
            and lead_len is not None
            and lead_ang is not None
        )

        if lead_deltas is None or lead_strict is None or not lead_inputs_ok:
            if not has_recovered and (lead_deltas is None or not lead_inputs_ok):
                verdict = "no_recovered_stroke"
            elif lead_deltas is None or lead_strict is None:
                verdict = "no_single_segment_stroke"
            else:
                verdict = "incomplete_lead_row"
            comparisons.append({
                "id": eid,
                "verdict": verdict,
                "lead_rule_reproduced": False,
                "agrees_with_grader_best_covering": agrees_with_grader,
                "grader_pairing_verdict": grader_pairing_verdict,
                "line_form": row["form"],
                "has_recovered_stroke": has_recovered,
                "lead_stroke_index": lead_idx,
                "full_lead_nearest_stroke_index": full_lead_idx,
                "full_grader_best_covering_stroke_index": full_best_idx,
                "full_grader_inspected_stroke_index": inspected_idx,
                "full_grader_paired_stroke_index": full_paired_idx,
                "lead_stroke_index_match": (lead_idx == full_lead_idx),
                "lead_endpoint_errors_mm_aligned": None,
                "full_endpoint_errors_mm": None,
                "max_endpoint_diff_mm": None,
                "lead_signed_length_error_mm": lead_len,
                "full_signed_length_error_mm": None,
                "length_diff_mm": None,
                "lead_angle_error_deg": lead_ang,
                "full_angle_error_deg": None,
                "lead_failed_basic_checks": lrow.get("failed_basic_checks"),
                "full_all_failed_predicates": None,
                "full_first_failed_predicate": None,
                "grader_inspected_first_failed_predicate": row["first_failed_predicate"],
                "checks_match": False,
                "causal_class": row["causal_class"],
                "end_a_along_mm": None,
                "end_b_along_mm": None,
            })
            continue

        full_eps = [lead_deltas["end_a"]["euclidean_mm"], lead_deltas["end_b"]["euclidean_mm"]]
        # Match lead's 2-element endpoint_errors_mm against full (a, b) with best ordering
        le0, le1 = lead_eps_raw
        if abs(le0 - full_eps[0]) + abs(le1 - full_eps[1]) <= abs(le0 - full_eps[1]) + abs(le1 - full_eps[0]):
            ep_diffs = [full_eps[0] - le0, full_eps[1] - le1]
            ordered_lead_eps = [le0, le1]
        else:
            ep_diffs = [full_eps[0] - le1, full_eps[1] - le0]
            ordered_lead_eps = [le1, le0]
        max_ep_diff = max(abs(ep_diffs[0]), abs(ep_diffs[1]))
        full_len = lead_deltas["signed_length_error_mm"]
        len_diff = full_len - lead_len
        ang_diff_val = lead_deltas["angle_error_deg"] - lead_ang

        # Compare failed_basic_checks against the lead-rule stroke's own strict predicates
        lead_all_failed = lead_strict["all_failed_predicates"]
        lead_first_failed = lead_strict["first_failed_predicate"]
        full_basic = [p for p in lead_all_failed if p in ("endpoint", "angle", "length")]
        checks_match = set(lrow.get("failed_basic_checks", [])) == set(full_basic)
        lead_idx_match = (lead_idx == full_lead_idx)
        sign_match = (
            (abs(full_len) <= 1e-6 and abs(lead_len) <= 1e-6)
            or ((full_len >= 0) == (lead_len >= 0))
        )
        # SVG 2-decimal rounding at 600 DPI is <= 0.005 px = 0.00021 mm per coord (<= ~0.0006 mm sum)
        numeric_close = max_ep_diff <= 0.002 and abs(len_diff) <= 0.002 and abs(ang_diff_val) <= 0.05
        lead_reproduced = bool(lead_idx_match and checks_match and sign_match and numeric_close)
        verdict = "confirmed" if lead_reproduced else "refuted"

        comparisons.append({
            "id": eid,
            "verdict": verdict,
            "lead_rule_reproduced": lead_reproduced,
            "agrees_with_grader_best_covering": agrees_with_grader,
            "grader_pairing_verdict": grader_pairing_verdict,
            "line_form": row["form"],
            "has_recovered_stroke": has_recovered,
            "lead_stroke_index": lead_idx,
            "full_lead_nearest_stroke_index": full_lead_idx,
            "full_grader_best_covering_stroke_index": full_best_idx,
            "full_grader_inspected_stroke_index": inspected_idx,
            "full_grader_paired_stroke_index": full_paired_idx,
            "lead_stroke_index_match": lead_idx_match,
            "lead_endpoint_errors_mm_aligned": ordered_lead_eps,
            "full_endpoint_errors_mm": [round(full_eps[0], 6), round(full_eps[1], 6)],
            "max_endpoint_diff_mm": round(max_ep_diff, 6),
            "lead_signed_length_error_mm": lead_len,
            "full_signed_length_error_mm": round(full_len, 6),
            "length_diff_mm": round(len_diff, 6),
            "lead_angle_error_deg": lead_ang,
            "full_angle_error_deg": round(lead_deltas["angle_error_deg"], 6),
            "lead_failed_basic_checks": lrow.get("failed_basic_checks", []),
            "full_all_failed_predicates": lead_all_failed,
            "full_first_failed_predicate": lead_first_failed,
            "grader_inspected_first_failed_predicate": row["first_failed_predicate"],
            "checks_match": checks_match,
            "causal_class": row["causal_class"],
            "end_a_along_mm": round(lead_deltas["end_a"]["along_outward_mm"], 6),
            "end_b_along_mm": round(lead_deltas["end_b"]["along_outward_mm"], 6),
        })
    confirmed_n = sum(1 for c in comparisons if c["verdict"] == "confirmed")
    refuted_n = sum(1 for c in comparisons if c["verdict"] == "refuted")
    non_comparable_n = len(comparisons) - confirmed_n - refuted_n
    grader_agree_n = sum(1 for c in comparisons if c.get("agrees_with_grader_best_covering") is True)
    grader_disagree_n = sum(1 for c in comparisons if c.get("agrees_with_grader_best_covering") is False)
    return {
        "lead_revision": lead_diag.get("revision"),
        "lead_row_count": len(comparisons),
        "confirmed_count": confirmed_n,
        "refuted_count": refuted_n,
        "non_comparable_count": non_comparable_n,
        "grader_best_covering_agreement_count": grader_agree_n,
        "grader_best_covering_disagreement_count": grader_disagree_n,
        "rows": comparisons,
    }


# ----------------------------------------------------------------------------- markdown table formatting


def format_ledger_markdown(ledger, title=None):
    """Render a readable Markdown summary and full 27-row table for a ledger."""
    m = ledger["grade_metrics"]
    T = ledger["tolerances_mm"]
    reg = ledger["registration"]["used"]
    lines = []
    heading = title or f"CAD Causal Ledger: {ledger['case_id']} ({ledger['dpi']} DPI)"
    lines.append(f"# {heading}")
    lines.append("")
    lines.append(
        f"- Registration used: `{reg['method']}`, scale `{reg['px_per_mm_x']:.9f} px/mm` "
        f"(`mm_per_px = {reg['mm_per_px']:.12f}`), offset `({reg['offset_px'][0]}, {reg['offset_px'][1]}) px`."
    )
    if "rounded_viewport_meet" in ledger["registration"]:
        rv = ledger["registration"]["rounded_viewport_meet"]
        status = (
            "verified from manifest"
            if rv.get("renderer_verified") and not rv.get("hypothetical")
            else "hypothetical, unverified renderer"
        )
        lines.append(
            f"- Rounded-viewport `meet` alternative (`{rv['method']}`, {status}): scale `{rv['px_per_mm']:.9f} px/mm`, "
            f"offset `({rv['offset_px'][0]:.4f}, {rv['offset_px'][1]:.4f}) px`, "
            f"max disagreement `{rv['max_disagreement_vs_declared_px']:.4f} px` "
            f"(`{rv['max_disagreement_vs_declared_mm']:.5f} mm`)."
        )
    lines.append(
        f"- Tolerances (`{ledger['tolerances_version']}`): endpoint `{T['endpoint']:.5f} mm`, "
        f"length `{T['length']:.5f} mm`, angle `{T['angle']:.1f} deg`, width `{T['width']:.5f} mm`, "
        f"straightness `{ledger['straightness_tolerance_mm']:.5f} mm`."
    )
    lines.append(
        f"- Metrics: presence `{m['line_geometry_presence']['numerator']}/{m['line_geometry_presence']['denominator']}`, "
        f"two-anchor `{m['line_two_anchor']['numerator']}/{m['line_two_anchor']['denominator']}`, "
        f"two-anchor precision `{m['line_two_anchor_precision']['numerator']}/{m['line_two_anchor_precision']['denominator']}`, "
        f"width `{m['line_width_correct']['numerator']}/{m['line_width_correct']['denominator']}`, "
        f"circle `{m['circle_complete']['numerator']}/{m['circle_complete']['denominator']}` "
        f"(analytic `{m['circle_analytic_export']['numerator']}/{m['circle_analytic_export']['denominator']}`), "
        f"arcs `{m['arc_complete']['numerator']}/{m['arc_complete']['denominator']}` "
        f"(analytic `{m['arc_analytic_export']['numerator']}/{m['arc_analytic_export']['denominator']}`)."
    )
    if ledger.get("paint_summary"):
        ps = ledger["paint_summary"]
        lines.append(
            f"- Full-image paint (`luminance < 128`): source ink `{ps['source_ink_px']}` px, "
            f"accepted `{ps['accepted_paint_px']}` px (stroke `{ps['stroke_owned_source_ink_px']}` px, "
            f"fill `{ps['fill_owned_source_ink_px']}` px), lost `{ps['lost_source_ink_px']}` px, "
            f"extra `{ps['extra_paint_px']}` px (`extra_beyond_2px = {ps['extra_paint_beyond_2px']}` px)."
        )
    lines.append("- Causal class counts: " + ", ".join(f"`{k}`: {v}" for k, v in sorted(ledger["causal_class_counts"].items())))
    lines.append("")
    header = (
        "| # | Truth ID | Role | Len (mm) | W (mm) | Form | Paired | BestCov | Lead1s | Segs | "
        "End A out (mm/px) | End A acr (mm) | End B out (mm/px) | End B acr (mm) | "
        "dLen (mm/px) | dAng (deg) | dW (mm) | First Fail | End A / B Roles | End A / B Owners | Causal Class |"
    )
    sep = "|---:|---|---|---:|---:|---|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|---|---|"
    lines.append(header)
    lines.append(sep)
    def _fmt_owner(own):
        sids = ",".join(f"S{s['stroke_index']}" for s in own["nearby_strokes"][:3])
        summ = own["owner_summary"]
        if summ == "fill_only":
            return f"fill({sids})" if sids else "fill_only"
        if summ == "stroke+fill":
            return f"{sids}+fill" if sids else "stroke+fill"
        if summ == "stroke_only":
            return sids or "stroke_only"
        return summ

    for idx, r in enumerate(ledger["lines"], 1):
        d = r["deltas"]
        w = r["width"]
        pa = f"S{r['grader_paired_stroke_index']}" if r["grader_paired_stroke_index"] is not None else "-"
        bc = f"S{r['grader_best_covering_stroke_index']}" if r["grader_best_covering_stroke_index"] is not None else "-"
        ld = f"S{r['lead_nearest_single_stroke_index']}" if r["lead_nearest_single_stroke_index"] is not None else "-"
        sc = str(r["segment_count"]) if r["segment_count"] is not None else "-"
        if d is not None:
            ea_out = f"{d['end_a']['along_outward_mm']:+.4f} / {d['end_a']['along_outward_px']:+.1f}"
            ea_acr = f"{d['end_a']['across_mm']:+.4f}"
            eb_out = f"{d['end_b']['along_outward_mm']:+.4f} / {d['end_b']['along_outward_px']:+.1f}"
            eb_acr = f"{d['end_b']['across_mm']:+.4f}"
            dlen = f"{d['signed_length_error_mm']:+.4f} / {d['signed_length_error_px']:+.1f}"
            dang = f"{d['angle_error_deg']:.3f}"
        else:
            ea_out = ea_acr = eb_out = eb_acr = dlen = dang = "-"
        dw = f"{w['signed_width_error_mm']:+.4f}" if w["signed_width_error_mm"] is not None else "-"
        ff = r["first_failed_predicate"] or "pass"
        eroles = f"{r['end_roles']['end_a']['role']} / {r['end_roles']['end_b']['role']}"
        eowns = f"{_fmt_owner(r['end_ownership']['end_a'])} / {_fmt_owner(r['end_ownership']['end_b'])}"
        lines.append(
            f"| {idx} | `{r['id']}` | {r['role']} | {r['truth_length_mm']:.2f} | {r['truth_width_mm']:.2f} | "
            f"{r['form']} | {pa} | {bc} | {ld} | {sc} | {ea_out} | {ea_acr} | {eb_out} | {eb_acr} | "
            f"{dlen} | {dang} | {dw} | `{ff}` | {eroles} | {eowns} | `{r['causal_class']}` |"
        )
    lines.append("")
    lines.append("## Unscored Limits (Frozen Evaluator)")
    for item in ledger["not_scored"]:
        lines.append(f"- {item}")
    lines.append("")
    return "\n".join(lines)


# ----------------------------------------------------------------------------- pure-stdlib local view renderer


def _set_px(buf, w, h, x, y, rgba, alpha=1.0):
    if not (0 <= x < w and 0 <= y < h):
        return
    o = (y * w + x) * 4
    if alpha >= 1.0:
        buf[o] = rgba[0]
        buf[o + 1] = rgba[1]
        buf[o + 2] = rgba[2]
        buf[o + 3] = 255
    else:
        inv = 1.0 - alpha
        buf[o] = int(round(buf[o] * inv + rgba[0] * alpha))
        buf[o + 1] = int(round(buf[o + 1] * inv + rgba[1] * alpha))
        buf[o + 2] = int(round(buf[o + 2] * inv + rgba[2] * alpha))
        buf[o + 3] = 255


def _draw_line(buf, w, h, x0, y0, x1, y1, color, thickness=1, alpha=1.0):
    ix0, iy0, ix1, iy1 = int(round(x0)), int(round(y0)), int(round(x1)), int(round(y1))
    dx, dy = abs(ix1 - ix0), abs(iy1 - iy0)
    sx = 1 if ix0 < ix1 else -1
    sy = 1 if iy0 < iy1 else -1
    err = dx - dy
    r = max(0, thickness // 2)
    while True:
        for oy in range(-r, r + 1):
            for ox in range(-r, r + 1):
                _set_px(buf, w, h, ix0 + ox, iy0 + oy, color, alpha)
        if ix0 == ix1 and iy0 == iy1:
            break
        e2 = 2 * err
        if e2 > -dy:
            err -= dy
            ix0 += sx
        if e2 < dx:
            err += dx
            iy0 += sy


def _draw_square_marker(buf, w, h, x, y, radius, color):
    cx, cy = int(round(x)), int(round(y))
    for d in range(-radius, radius + 1):
        _set_px(buf, w, h, cx + d, cy - radius, color)
        _set_px(buf, w, h, cx + d, cy + radius, color)
        _set_px(buf, w, h, cx - radius, cy + d, color)
        _set_px(buf, w, h, cx + radius, cy + d, color)
    for d in range(-radius - 2, radius + 3):
        if abs(d) >= radius - 1:
            _set_px(buf, w, h, cx + d, cy, color)
            _set_px(buf, w, h, cx, cy + d, color)


def _draw_diamond_marker(buf, w, h, x, y, radius, color):
    cx, cy = int(round(x)), int(round(y))
    for d in range(radius + 1):
        _set_px(buf, w, h, cx + d, cy - (radius - d), color)
        _set_px(buf, w, h, cx - d, cy - (radius - d), color)
        _set_px(buf, w, h, cx + d, cy + (radius - d), color)
        _set_px(buf, w, h, cx - d, cy + (radius - d), color)
    _set_px(buf, w, h, cx, cy, color)


def _render_crop_panel(
    src_rgba,
    img_w,
    img_h,
    crop_box,
    out_w,
    out_h,
    mode,
    paint_planes,
    reg,
    truth_items_tuple,
    target_truth_line,
    strokes,
    inspected_idx,
    markers,
):
    """Render one panel (source, truth, output, or endpoint zoom) to an RGBA bytearray."""
    x0, y0, x1, y1 = crop_box
    cw = max(1.0, x1 - x0)
    ch = max(1.0, y1 - y0)
    scale = min(out_w / cw, out_h / ch)
    ox = (out_w - cw * scale) * 0.5
    oy = (out_h - ch * scale) * 0.5

    def to_panel(px_pt):
        return (ox + (px_pt[0] - x0) * scale, oy + (px_pt[1] - y0) * scale)

    buf = bytearray(b"\xf5\xf5\xf5\xff" * (out_w * out_h))
    in_ink = paint_planes.in_ink if paint_planes else None
    rec_ink = paint_planes.rec_ink if paint_planes else None
    str_ink = paint_planes.str_ink if paint_planes else None

    for py in range(out_h):
        sy = int(math.floor(y0 + (py - oy) / scale))
        if not (0 <= sy < img_h):
            continue
        for px in range(out_w):
            sx = int(math.floor(x0 + (px - ox) / scale))
            if not (0 <= sx < img_w):
                continue
            si = sy * img_w + sx
            o = (py * out_w + px) * 4
            if mode == "source":
                so = si * 4
                buf[o] = src_rgba[so]
                buf[o + 1] = src_rgba[so + 1]
                buf[o + 2] = src_rgba[so + 2]
                buf[o + 3] = 255
            elif mode == "truth":
                # Lighten source ink to soft grey so truth geometry stands out clearly
                g = src_rgba[si * 4]
                lg = int(170 + (g / 255.0) * 85)
                buf[o] = buf[o + 1] = buf[o + 2] = lg
                buf[o + 3] = 255
            else:
                # Output / endpoint zoom: paint ownership map
                if in_ink is not None and rec_ink is not None:
                    a = in_ink[si] != 0
                    b = rec_ink[si] != 0
                    if a and b:
                        if str_ink is not None and str_ink[si] != 0:
                            col = (180, 232, 185)  # stroke-owned source ink (soft green)
                        else:
                            col = (248, 214, 148)  # fill-owned source ink (amber)
                    elif a and not b:
                        col = (235, 75, 75)        # lost source ink (red)
                    elif b and not a:
                        col = (232, 140, 235)      # extra paint on paper (magenta)
                    else:
                        col = (255, 255, 255)
                else:
                    g = src_rgba[si * 4]
                    col = (g, g, g)
                buf[o], buf[o + 1], buf[o + 2], buf[o + 3] = col[0], col[1], col[2], 255

    t_lines, t_circles, t_arcs, zones = truth_items_tuple

    if mode in ("truth", "zoom"):
        # Context truth geometry (subtle steel blue)
        ctx_col = (110, 155, 205)
        for tl in t_lines:
            if target_truth_line is not None and tl["id"] == target_truth_line["id"]:
                continue
            p0 = to_panel(reg.to_px(tl["a"]))
            p1 = to_panel(reg.to_px(tl["b"]))
            _draw_line(buf, out_w, out_h, p0[0], p0[1], p1[0], p1[1], ctx_col, 1, 0.85)
        for ta in t_arcs:
            pts = arc_samples(ta["center"], ta["r_mm"], ta["start_deg"], ta["sweep_deg"], 48)
            for p, q in zip(pts, pts[1:]):
                pp, pq = to_panel(reg.to_px(p)), to_panel(reg.to_px(q))
                _draw_line(buf, out_w, out_h, pp[0], pp[1], pq[0], pq[1], ctx_col, 1, 0.85)
        for tc in t_circles:
            pts = arc_samples(tc["center"], tc["r_mm"], 0.0, 360.0, 64)
            for p, q in zip(pts, pts[1:]):
                pp, pq = to_panel(reg.to_px(p)), to_panel(reg.to_px(q))
                _draw_line(buf, out_w, out_h, pp[0], pp[1], pq[0], pq[1], ctx_col, 1, 0.85)
        for z in zones:
            if z["kind"] != "solid":
                continue
            zx0, zy0, zx1, zy1 = z["box_mm"]
            corners = [to_panel(reg.to_px(p)) for p in ((zx0, zy0), (zx1, zy0), (zx1, zy1), (zx0, zy1))]
            for p, q in zip(corners, corners[1:] + corners[:1]):
                _draw_line(buf, out_w, out_h, p[0], p[1], q[0], q[1], (150, 110, 40), 1, 0.9)
        # Highlight target truth line (deep cyan-blue)
        if target_truth_line is not None:
            pa = to_panel(reg.to_px(target_truth_line["a"]))
            pb = to_panel(reg.to_px(target_truth_line["b"]))
            _draw_line(buf, out_w, out_h, pa[0], pa[1], pb[0], pb[1], (0, 125, 220), 2, 1.0)

    if mode in ("output", "zoom"):
        # Draw all nearby recovered strokes (grey-orange for context, bright orange-red for inspected)
        for s in strokes:
            col = (225, 65, 0) if s["index"] == inspected_idx else (55, 115, 55)
            thick = 2 if s["index"] == inspected_idx else 1
            pts = s["points"]
            for p, q in zip(pts, pts[1:]):
                pp, pq = to_panel(reg.to_px(p)), to_panel(reg.to_px(q))
                _draw_line(buf, out_w, out_h, pp[0], pp[1], pq[0], pq[1], col, thick, 0.95)

    # Endpoint markers
    for m_kind, m_pt_mm, m_col in markers:
        mp = to_panel(reg.to_px(m_pt_mm))
        if m_kind == "truth":
            _draw_square_marker(buf, out_w, out_h, mp[0], mp[1], 6, m_col)
        elif m_kind == "recovered":
            _draw_diamond_marker(buf, out_w, out_h, mp[0], mp[1], 6, m_col)

    # Border
    border = (90, 95, 105)
    for x in range(out_w):
        _set_px(buf, out_w, out_h, x, 0, border)
        _set_px(buf, out_w, out_h, x, out_h - 1, border)
    for y in range(out_h):
        _set_px(buf, out_w, out_h, 0, y, border)
        _set_px(buf, out_w, out_h, out_w - 1, y, border)
    return buf


def _compose_horizontal(panels, panel_w, panel_h, gap=6):
    total_w = len(panels) * panel_w + (len(panels) - 1) * gap
    out = bytearray(b"\xff\xff\xff\xff" * (total_w * panel_h))
    for pi, pbuf in enumerate(panels):
        x_off = pi * (panel_w + gap)
        for y in range(panel_h):
            src_row = y * panel_w * 4
            dst_row = (y * total_w + x_off) * 4
            out[dst_row:dst_row + panel_w * 4] = pbuf[src_row:src_row + panel_w * 4]
    return total_w, panel_h, out


def _compose_vertical(panels, panel_w, panel_h_each, gap=4):
    total_h = len(panels) * panel_h_each + (len(panels) - 1) * gap
    out = bytearray(b"\xff\xff\xff\xff" * (panel_w * total_h))
    for pi, pbuf in enumerate(panels):
        y_off = pi * (panel_h_each + gap)
        for y in range(panel_h_each):
            src_row = y * panel_w * 4
            dst_row = ((y + y_off) * panel_w) * 4
            out[dst_row:dst_row + panel_w * 4] = pbuf[src_row:src_row + panel_w * 4]
    return out


def render_failing_entity_views(
    ledger,
    truth,
    geo,
    reg,
    input_png,
    recovered_png,
    recovered_strokes_png,
    out_dir,
    panel_size=260,
):
    """Generate 4-panel PNG local views (source, truth, output/paint, end zooms) for every failing entity."""
    os.makedirs(out_dir, exist_ok=True)
    img_w, img_h, src_rgba = pngio.read_png(input_png)
    paint_planes = PaintPlanes(input_png, recovered_png, recovered_strokes_png)
    strokes, _ = build_strokes(geo, reg)
    t_tuple = truth_items(truth)
    t_lines_by_id = {tl["id"]: tl for tl in t_tuple[0]}
    t_arcs_by_id = {ta["id"]: ta for ta in t_tuple[2]}

    generated = []
    case_tag = ledger["case_id"] or f"dpi{ledger['dpi']}"

    # 1. Failing truth lines (form != two_anchor)
    for row in ledger["lines"]:
        if row["two_anchor"]:
            continue
        eid = row["id"]
        tl = t_lines_by_id[eid]
        pa_px = reg.to_px(tl["a"])
        pb_px = reg.to_px(tl["b"])
        pad_px = max(2.2, 3.0 * tl["width_mm"]) / reg.mm_per_px
        xs = [pa_px[0], pb_px[0]]
        ys = [pa_px[1], pb_px[1]]
        if row["deltas"] is not None:
            ra_px = reg.to_px(row["deltas"]["recovered_a_mm"])
            rb_px = reg.to_px(row["deltas"]["recovered_b_mm"])
            xs.extend([ra_px[0], rb_px[0]])
            ys.extend([ra_px[1], rb_px[1]])
        crop_box = (
            max(0.0, min(xs) - pad_px),
            max(0.0, min(ys) - pad_px),
            min(float(img_w), max(xs) + pad_px),
            min(float(img_h), max(ys) + pad_px),
        )
        truth_markers = [("truth", tl["a"], (0, 145, 70)), ("truth", tl["b"], (0, 90, 210))]
        out_markers = list(truth_markers)
        if row["deltas"] is not None:
            out_markers.append(("recovered", row["deltas"]["recovered_a_mm"], (215, 25, 25)))
            out_markers.append(("recovered", row["deltas"]["recovered_b_mm"], (190, 0, 160)))

        p_src = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "source",
            paint_planes, reg, t_tuple, tl, strokes, row["inspected_stroke_index"], [],
        )
        p_tr = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "truth",
            paint_planes, reg, t_tuple, tl, strokes, row["inspected_stroke_index"], truth_markers,
        )
        p_out = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "output",
            paint_planes, reg, t_tuple, tl, strokes, row["inspected_stroke_index"], out_markers,
        )

        # Panel 4: stacked tight endpoint zooms (End A top, End B bottom)
        half_h = (panel_size - 4) // 2
        zoom_rad_px = max(1.8, 2.5 * tl["width_mm"]) / reg.mm_per_px
        zoom_panels = []
        for end_pt, rec_key in ((tl["a"], "recovered_a_mm"), (tl["b"], "recovered_b_mm")):
            epx = reg.to_px(end_pt)
            zrad = zoom_rad_px
            if row["deltas"] is not None:
                rpx = reg.to_px(row["deltas"][rec_key])
                zrad = max(zrad, dist(epx, rpx) * 1.45 + 6.0)
            zbox = (
                max(0.0, epx[0] - zrad),
                max(0.0, epx[1] - zrad * (half_h / panel_size)),
                min(float(img_w), epx[0] + zrad),
                min(float(img_h), epx[1] + zrad * (half_h / panel_size)),
            )
            zoom_panels.append(_render_crop_panel(
                src_rgba, img_w, img_h, zbox, panel_size, half_h, "zoom",
                paint_planes, reg, t_tuple, tl, strokes, row["inspected_stroke_index"], out_markers,
            ))
        p_zoom = _compose_vertical(zoom_panels, panel_size, half_h, gap=4)
        # Ensure exact height == panel_size
        if len(p_zoom) < panel_size * panel_size * 4:
            p_zoom += b"\xff\xff\xff\xff" * (panel_size * panel_size - len(p_zoom) // 4)

        cw, ch, comp = _compose_horizontal([p_src, p_tr, p_out, p_zoom], panel_size, panel_size)
        fname = f"{case_tag}__{eid}.png"
        fpath = os.path.join(out_dir, fname)
        pngio.write_png(fpath, cw, ch, bytes(comp))
        generated.append({
            "case_id": case_tag,
            "entity_id": eid,
            "kind": "line",
            "form": row["form"],
            "first_failed_predicate": row["first_failed_predicate"],
            "causal_class": row["causal_class"],
            "file": fname,
            "width_px": cw,
            "height_px": ch,
        })

    # 2. Failing arcs (if any, e.g. clean-300 / clean-150)
    for arow in ledger["arcs"]:
        if arow["complete"] and arow["export"] == "dxf_bulge_arc":
            continue
        aid = arow["id"]
        ta = t_arcs_by_id[aid]
        pts = arc_samples(ta["center"], ta["r_mm"], ta["start_deg"], ta["sweep_deg"], 48)
        pxs = [reg.to_px(p) for p in pts]
        pad_px = max(2.2, 3.0 * ta["width_mm"]) / reg.mm_per_px
        crop_box = (
            max(0.0, min(p[0] for p in pxs) - pad_px),
            max(0.0, min(p[1] for p in pxs) - pad_px),
            min(float(img_w), max(p[0] for p in pxs) + pad_px),
            min(float(img_h), max(p[1] for p in pxs) + pad_px),
        )
        markers = [("truth", pts[0], (0, 145, 70)), ("truth", pts[-1], (0, 90, 210))]
        p_src = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "source",
            paint_planes, reg, t_tuple, None, strokes, arow.get("best_stroke_index"), [],
        )
        p_tr = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "truth",
            paint_planes, reg, t_tuple, None, strokes, arow.get("best_stroke_index"), markers,
        )
        p_out = _render_crop_panel(
            src_rgba, img_w, img_h, crop_box, panel_size, panel_size, "output",
            paint_planes, reg, t_tuple, None, strokes, arow.get("best_stroke_index"), markers,
        )
        cw, ch, comp = _compose_horizontal([p_src, p_tr, p_out], panel_size, panel_size)
        fname = f"{case_tag}__{aid}.png"
        fpath = os.path.join(out_dir, fname)
        pngio.write_png(fpath, cw, ch, bytes(comp))
        generated.append({
            "case_id": case_tag,
            "entity_id": aid,
            "kind": "arc",
            "form": "complete_non_analytic" if arow["complete"] else "incomplete_arc",
            "first_failed_predicate": arow["export"] if arow["complete"] else "arc_sweep_coverage",
            "causal_class": "arc_degradation_lower_dpi",
            "file": fname,
            "width_px": cw,
            "height_px": ch,
        })

    return generated


def write_views_index_html(out_dir, all_views, ledgers):
    """Write a standalone HTML gallery linking all local crops and stating unscored limits."""
    esc = html.escape
    cards = []
    for v in all_views:
        cards.append(
            f"<figure><h3>{esc(v['case_id'])} : {esc(v['entity_id'])} ({esc(v['kind'])})</h3>"
            f"<p class='meta'>form=<code>{esc(v['form'])}</code> | "
            f"first_fail=<code>{esc(str(v['first_failed_predicate']))}</code> | "
            f"class=<code>{esc(v['causal_class'])}</code></p>"
            f"<img src='{esc(v['file'])}' alt='{esc(v['entity_id'])}'></figure>"
        )
    limits_li = "".join(f"<li>{esc(x)}</li>" for x in NOT_SCORED)
    doc = (
        "<!doctype html><html><head><meta charset='utf-8'>"
        "<title>IMPROVE-04 Local Views of Failing CAD Entities</title>"
        "<style>body{font:14px system-ui,sans-serif;margin:20px;max-width:1400px;background:#f8f9fb;color:#1b222c}"
        "figure{background:#fff;border:1px solid #cbd2dc;padding:12px;margin:0 0 16px}"
        "h3{margin:0 0 4px;font-size:15px}.meta{margin:0 0 8px;font-size:13px;color:#4a5568}"
        "img{max-width:100%;image-rendering:pixelated;border:1px solid #ddd}"
        ".legend{background:#fff;border:1px solid #cbd2dc;padding:12px;margin-bottom:16px;font-size:13px}"
        "</style></head><body>"
        "<h1>IMPROVE-04 Local Views for Failing CAD Entities</h1>"
        "<div class='legend'><strong>Panels (left to right):</strong> "
        "(1) Source raster crop; (2) Truth overlay (blue target line, steel-blue context, green square = End A, blue square = End B); "
        "(3) Output + paint ownership map (soft green = stroke-owned source ink, amber = fill-owned source ink, red = lost source ink, "
        "magenta = extra paint on paper; orange-red = inspected stroke; red/purple diamonds = recovered End A / End B); "
        "(4) Tight endpoint zooms (End A top, End B bottom).</div>"
        + "\n".join(cards)
        + "<h2>Unscored Limits (Frozen Evaluator, Stated Not Silently Fixed)</h2><ul>"
        + limits_li
        + "</ul></body></html>\n"
    )
    with open(os.path.join(out_dir, "index.html"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(doc)


# ----------------------------------------------------------------------------- helpers & CLI


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def dump_json(path, obj):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(obj, fh, indent=2, ensure_ascii=False, allow_nan=False)
        fh.write("\n")


def load_json(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def main(argv=None):
    ap = argparse.ArgumentParser(description="Build full-precision CAD diagnostic ledger and local views.")
    ap.add_argument("--truth", required=True, help="Path to truth.json")
    ap.add_argument("--geometry", required=True, help="Path to full-precision geometry.json")
    ap.add_argument("--dpi", type=float, required=True, help="Declared nominal DPI (e.g. 600)")
    ap.add_argument("--case-id", required=True, help="Case identifier (e.g. clean-600)")
    ap.add_argument("--dxf", help="Path to recovered.dxf")
    ap.add_argument("--input-png", help="Path to input raster PNG")
    ap.add_argument("--recovered-png", help="Path to full rendered recovered.png")
    ap.add_argument("--recovered-strokes-png", help="Path to strokes-only recovered-strokes.png")
    ap.add_argument("--case-manifest", help="Path to case manifest.json")
    ap.add_argument("--reference-svg", help="Path to original reference.svg")
    ap.add_argument("--lead-diagnostic", help="Optional lead diagnostic JSON to confirm or refute")
    ap.add_argument("--out-json", required=True, help="Output ledger JSON path")
    ap.add_argument("--out-md", help="Output readable Markdown table path")
    ap.add_argument("--views-dir", help="Optional output directory for failing-entity PNG local views")
    args = ap.parse_args(argv)

    truth = load_json(args.truth)
    geo = load_json(args.geometry)
    dxf_text = None
    if args.dxf:
        with open(args.dxf, encoding="utf-8", errors="replace") as fh:
            dxf_text = fh.read()
    case_manifest = load_json(args.case_manifest) if args.case_manifest else None
    page_w = float(truth["page"]["width_mm"])
    page_h = float(truth["page"]["height_mm"])
    case = {
        "case_id": args.case_id,
        "dpi": args.dpi,
        "variant": case_manifest.get("variant") if case_manifest else None,
        "page_mm": [page_w, page_h],
        "pixel_size": [geo["width"], geo["height"]],
        "transform": "px = mm * dpi / 25.4",
    }
    reg = Registration(args.dpi / 25.4, args.dpi / 25.4, 0.0, 0.0, method="declared")
    ledger = build_line_ledger(
        truth,
        geo,
        case,
        reg=reg,
        dxf_text=dxf_text,
        input_png=args.input_png,
        recovered_png=args.recovered_png,
        recovered_strokes_png=args.recovered_strokes_png,
        case_manifest=case_manifest,
        reference_svg=args.reference_svg,
    )
    if args.lead_diagnostic:
        lead = load_json(args.lead_diagnostic)
        ledger["lead_diagnostic_comparison"] = compare_lead_diagnostic(ledger, lead)

    dump_json(args.out_json, ledger)
    if args.out_md:
        os.makedirs(os.path.dirname(os.path.abspath(args.out_md)), exist_ok=True)
        with open(args.out_md, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(format_ledger_markdown(ledger))
    if args.views_dir and args.input_png and args.recovered_png:
        views = render_failing_entity_views(
            ledger, truth, geo, reg,
            args.input_png, args.recovered_png, args.recovered_strokes_png, args.views_dir,
        )
        dump_json(os.path.join(args.views_dir, f"{args.case_id}-views.json"), views)
        all_views = []
        for fn in sorted(os.listdir(args.views_dir)):
            if fn.endswith("-views.json"):
                all_views.extend(load_json(os.path.join(args.views_dir, fn)))
        write_views_index_html(args.views_dir, all_views, [ledger])
    return 0


if __name__ == "__main__":
    sys.exit(main())
