"""Unit and control tests for tools/cad_reference/diagnostics.py.

Covers:
  - Signed along-axis (outward-positive) and across-axis endpoint errors & reversal invariance.
  - Segment selection (multi-segment polylines, non-straight cubics, filled-only silhouettes).
  - Ambiguous matching (two candidate strokes, bipartite displacement, separate lead rule).
  - Strict-failure explanation in exact grader evaluation order (all 6 predicates).
  - Alpha-aware stroke vs fill paint ownership.
  - Ledger count parity against score_case across all 25 existing controls, a 27-line
    acceptance-count regression fixture, and (when present locally) the live clean-600 trace.
"""

import json
import math
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from cad_reference import controls as C  # noqa: E402
from cad_reference import diagnostics as D  # noqa: E402
from cad_reference import pngio  # noqa: E402
from cad_reference.grade import build_strokes, score_case, tolerances_for  # noqa: E402
from cad_reference.registration import Registration  # noqa: E402


class SignAndOrientationControls(unittest.TestCase):
    def test_horizontal_overshoot_undershoot_and_across_signs(self):
        reg = Registration(10.0, 10.0, 0.0, 0.0, method="declared")
        # Truth: (10, 20) -> (30, 20), length = 20, u = (1, 0), left normal n = (0, 1) (y-down)
        # Recovered overshoots End A outward by +0.4 (x=9.6), undershoots End B by -0.3 (x=29.7),
        # and shifts +0.1 in +y (along left normal n).
        d = D.line_endpoint_deltas((10.0, 20.0), (30.0, 20.0), (9.6, 20.1), (29.7, 20.1), reg)
        self.assertFalse(d["reversed"])
        self.assertAlmostEqual(d["end_a"]["along_outward_mm"], +0.4, places=9)
        self.assertAlmostEqual(d["end_a"]["along_outward_px"], +4.0, places=9)
        self.assertAlmostEqual(d["end_a"]["across_mm"], +0.1, places=9)
        self.assertAlmostEqual(d["end_a"]["across_px"], +1.0, places=9)
        self.assertAlmostEqual(d["end_b"]["along_outward_mm"], -0.3, places=9)
        self.assertAlmostEqual(d["end_b"]["along_outward_px"], -3.0, places=9)
        self.assertAlmostEqual(d["end_b"]["across_mm"], +0.1, places=9)
        self.assertAlmostEqual(d["signed_length_error_mm"], +0.1, places=9)
        self.assertAlmostEqual(d["signed_length_error_px"], +1.0, places=9)
        self.assertAlmostEqual(d["angle_error_deg"], 0.0, places=9)

    def test_reversed_stroke_preserves_end_identity_and_signs(self):
        reg = Registration(20.0, 20.0, 0.5, -0.25, method="declared")
        a, b = (10.0, 10.0), (20.0, 20.0)  # 45-deg diagonal, u = (1/sqrt2, 1/sqrt2)
        s2 = math.sqrt(2.0)
        # End A pulled inward by 0.5 mm; End B pushed outward by 0.25 mm; across shift -0.2 mm
        pa = (a[0] + 0.5 / s2 + 0.2 / s2, a[1] + 0.5 / s2 - 0.2 / s2)
        pb = (b[0] + 0.25 / s2 + 0.2 / s2, b[1] + 0.25 / s2 - 0.2 / s2)
        fwd = D.line_endpoint_deltas(a, b, pa, pb, reg)
        rev = D.line_endpoint_deltas(a, b, pb, pa, reg)
        self.assertFalse(fwd["reversed"])
        self.assertTrue(rev["reversed"])
        for end_k in ("end_a", "end_b"):
            for field in ("along_outward_mm", "along_outward_px", "across_mm", "across_px", "euclidean_mm"):
                self.assertAlmostEqual(fwd[end_k][field], rev[end_k][field], places=9)
        self.assertAlmostEqual(fwd["end_a"]["along_outward_mm"], -0.5, places=9)
        self.assertAlmostEqual(fwd["end_b"]["along_outward_mm"], +0.25, places=9)
        self.assertAlmostEqual(fwd["end_a"]["across_mm"], -0.2, places=9)
        self.assertAlmostEqual(fwd["signed_length_error_mm"], -0.25, places=9)
        self.assertAlmostEqual(rev["signed_length_error_mm"], -0.25, places=9)

    def test_rigid_translation_gives_opposite_end_signs_and_zero_length_error(self):
        reg = Registration(10.0, 10.0)
        # Vertical truth (5, 10) -> (5, 30), shifted downward (+y) by 0.4 mm
        d = D.line_endpoint_deltas((5.0, 10.0), (5.0, 30.0), (5.0, 10.4), (5.0, 30.4), reg)
        self.assertAlmostEqual(d["end_a"]["along_outward_mm"], -0.4, places=9)
        self.assertAlmostEqual(d["end_b"]["along_outward_mm"], +0.4, places=9)
        self.assertAlmostEqual(d["signed_length_error_mm"], 0.0, places=9)


class SegmentSelectionControls(unittest.TestCase):
    def test_multi_segment_stroke_vs_separate_lead_nearest_single_segment(self):
        # Truth: vertical shoulder (50, 20)->(50, 24) and horizontal arm (50, 24)->(70, 24).
        # Recovered: S0 = 3-seg bevel+vertical+bevel covering shoulder; S1 = 1-seg horizontal arm.
        truth = C.truth([
            C.t_line("shoulder", (50, 20), (50, 24), width=0.7),
            C.t_line("arm", (50, 24), (70, 24), width=0.7),
        ])
        s0_poly = C.polyline([(49.7, 20.0), (50.0, 20.3), (50.0, 23.7), (50.3, 24.0)], width=0.7)
        s1_line = C.line((50.3, 24.0), (70.0, 24.0), width=0.7)
        ledger = D.build_line_ledger(truth, C.geo([s0_poly, s1_line]), C.CASE)
        sh_row, arm_row = ledger["lines"]

        self.assertEqual(sh_row["form"], "present_not_two_anchor")
        self.assertIsNone(sh_row["grader_paired_stroke_index"])
        self.assertEqual(sh_row["grader_best_covering_stroke_index"], 0)
        self.assertEqual(sh_row["inspected_stroke_index"], 0)
        self.assertEqual(sh_row["segment_count"], 3)
        self.assertEqual(sh_row["first_failed_predicate"], "segment_count")
        # Lead rule considers single-segment finite lines only -> selects S1, kept separate!
        self.assertEqual(sh_row["lead_nearest_single_stroke_index"], 1)
        self.assertEqual(sh_row["causal_class"], "multi_segment_short_shoulder")

        self.assertEqual(arm_row["form"], "two_anchor")
        self.assertEqual(arm_row["grader_paired_stroke_index"], 1)
        self.assertIsNone(arm_row["first_failed_predicate"])

    def test_filled_silhouette_only_reports_no_inspected_stroke(self):
        truth, geo, _ = C.controls()["fill_only_vs_stroke"]
        ledger = D.build_line_ledger(truth, geo, C.CASE)
        row = ledger["lines"][0]
        self.assertEqual(row["form"], "filled_silhouette_only")
        self.assertIsNone(row["grader_paired_stroke_index"])
        self.assertIsNone(row["inspected_stroke_index"])
        self.assertEqual(row["first_failed_predicate"], "filled_silhouette_only")
        self.assertEqual(row["causal_class"], "filled_silhouette_short_wall")


class AmbiguousMatchingControls(unittest.TestCase):
    def test_two_candidate_strokes_for_one_truth_line_records_ambiguity(self):
        # One truth line (10, 10)->(40, 10), two valid single-segment candidates:
        # S0 shifted +0.20 mm (higher cost), S1 exact (lower cost -> wins bipartite).
        truth = C.truth([C.t_line("L", (10, 10), (40, 10))])
        geo = C.geo([C.line((10, 10.2), (40, 10.2)), C.line((10, 10.0), (40, 10.0))])
        ledger = D.build_line_ledger(truth, geo, C.CASE)
        row = ledger["lines"][0]
        self.assertTrue(row["two_anchor"])
        self.assertTrue(row["ambiguous_strict_candidates"])
        self.assertEqual(row["grader_paired_stroke_index"], 1)
        self.assertEqual(row["lead_nearest_single_stroke_index"], 1)
        self.assertEqual([c["stroke_index"] for c in row["eligible_strict_candidates"]], [1, 0])
        self.assertEqual(row["eligible_strict_candidates"][0]["assigned_truth_id"], "L")
        self.assertIsNone(row["eligible_strict_candidates"][1]["assigned_truth_id"])

    def test_bipartite_competition_marks_displaced_truth_line(self):
        # Two close parallel truth lines (y=20.0 and y=20.25) with ONLY ONE recovered stroke
        # at y=20.05 (within endpoint tol 0.55 mm of both!). Both lines are eligible for S0,
        # but one-to-one bipartite matching assigns S0 to L1 (lower cost) and leaves L2 unmatched.
        truth = C.truth([
            C.t_line("L1", (10, 20.0), (50, 20.0)),
            C.t_line("L2", (10, 20.25), (50, 20.25)),
        ])
        geo = C.geo([C.line((10, 20.05), (50, 20.05))])
        ledger = D.build_line_ledger(truth, geo, C.CASE)
        r1, r2 = ledger["lines"]
        self.assertEqual(ledger["grade_metrics"]["line_two_anchor"]["numerator"], 1)
        self.assertTrue(r1["two_anchor"])
        self.assertEqual(r1["grader_paired_stroke_index"], 0)
        self.assertFalse(r2["two_anchor"])
        self.assertIsNone(r2["grader_paired_stroke_index"])
        self.assertTrue(r2["ambiguous_strict_candidates"])
        self.assertEqual(r2["eligible_strict_candidates"][0]["stroke_index"], 0)
        self.assertEqual(r2["eligible_strict_candidates"][0]["assigned_truth_id"], "L1")
        self.assertEqual(r2["first_failed_predicate"], "bipartite_unmatched")
        self.assertEqual(r2["causal_class"], "bipartite_unmatched")
        # Lead rule still identifies S0 independently
        self.assertEqual(r2["lead_nearest_single_stroke_index"], 0)


class StrictFailureExplanationControls(unittest.TestCase):
    def setUp(self):
        self.reg = Registration.from_case(C.CASE)  # 10 px/mm -> ep=0.55, len=0.70, angle=2.0, straight=0.02
        self.T = tolerances_for(self.reg.mm_per_px)
        self.tl = {"id": "L", "role": "main_structure", "width_mm": 0.5, "a": (10.0, 20.0), "b": (40.0, 20.0)}

    def _explain(self, stroke_dict, tl=None):
        strokes, _ = build_strokes(C.geo([stroke_dict]), self.reg)
        return D.explain_strict_stroke(tl or self.tl, strokes[0], self.T)

    def test_1_segment_count_is_first(self):
        ex = self._explain(C.polyline([(10, 20), (25, 20), (40, 20)]))
        self.assertFalse(ex["passed_all_strict_predicates"])
        self.assertEqual(ex["first_failed_predicate"], "segment_count")

    def test_2_straightness_precedes_endpoint_angle_length(self):
        bowed = C.line((10, 20), (40, 20))
        bowed["segments"][0]["p1"] = [20.0, 20.05]  # 0.05 > straightness cap 0.02 mm
        bowed["segments"][0]["p2"] = [30.0, 20.05]
        ex = self._explain(bowed)
        self.assertEqual(ex["first_failed_predicate"], "straightness")
        self.assertNotIn("endpoint", ex["all_failed_predicates"])

    def test_3_endpoint_precedes_length_when_both_fail(self):
        # Overshoot +0.8 mm at End A -> fails endpoint (0.8 > 0.55) AND length (0.8 > 0.70)
        ex = self._explain(C.line((9.2, 20), (40, 20)))
        self.assertEqual(ex["first_failed_predicate"], "endpoint")
        self.assertIn("length", ex["all_failed_predicates"])

    def test_4_drawn_curve_extent_precedes_angle_and_length(self):
        # Endpoints at y=20.545 pass endpoint (0.545 <= 0.55); control points bow +0.018 mm
        # further laterally (0.018 <= straightness cap 0.02), so curve midpoint sits at
        # 20.545 + 0.75 * 0.018 = 20.5585 > 0.55 -> fails drawn_curve_extent FIRST!
        s = C.line((10, 20.545), (40, 20.545))
        s["segments"][0]["p1"] = [20.0, 20.545 + 0.018]
        s["segments"][0]["p2"] = [30.0, 20.545 + 0.018]
        ex = self._explain(s)
        self.assertEqual(ex["first_failed_predicate"], "drawn_curve_extent")
        self.assertNotIn("straightness", ex["all_failed_predicates"])
        self.assertNotIn("endpoint", ex["all_failed_predicates"])

    def test_5_angle_precedes_length(self):
        # Short truth line (length=4 mm) rotated ~5 deg around midpoint: endpoints stay <= 0.2 mm
        # (< 0.55), length unchanged (0 <= 0.70), angle = 5 deg (> 2.0 deg).
        short_tl = {"id": "S", "role": "main_structure", "width_mm": 0.5, "a": (10.0, 20.0), "b": (14.0, 20.0)}
        rad = math.radians(5.0)
        dx, dy = 2.0 * math.cos(rad), 2.0 * math.sin(rad)
        ex = self._explain(C.line((12.0 - dx, 20.0 - dy), (12.0 + dx, 20.0 + dy)), tl=short_tl)
        self.assertEqual(ex["first_failed_predicate"], "angle")
        self.assertEqual(ex["all_failed_predicates"], ["angle"])

    def test_6_length_fails_alone_when_both_ends_under_endpoint_tol(self):
        # Each end undershoots 0.40 mm (< ep 0.55), so total length error = -0.80 mm (|0.80| > 0.70)
        ex = self._explain(C.line((10.40, 20.0), (39.60, 20.0)))
        self.assertEqual(ex["first_failed_predicate"], "length")
        self.assertEqual(ex["all_failed_predicates"], ["length"])

    def test_7_clean_pass(self):
        ex = self._explain(C.line((10.05, 20.0), (39.95, 20.0)))
        self.assertTrue(ex["passed_all_strict_predicates"])
        self.assertIsNone(ex["first_failed_predicate"])
        self.assertEqual(ex["all_failed_predicates"], [])
        self.assertIsNotNone(ex["grader_line_cost_mm"])


class PaintAlphaOwnershipControls(unittest.TestCase):
    def test_transparent_pixels_in_strokes_png_are_not_counted_as_stroke_ink(self):
        # 4x2 image: top row is black source ink; left 2px stroked (opaque black in strokes PNG),
        # right 2px filled only (transparent black (0,0,0,0) in strokes PNG, opaque black in rec PNG).
        w, h = 4, 2
        src = bytearray()
        rec = bytearray()
        stk = bytearray()
        for y in range(h):
            for x in range(w):
                if y == 0:
                    src += b"\x00\x00\x00\xff"
                    rec += b"\x00\x00\x00\xff"
                    stk += b"\x00\x00\x00\xff" if x < 2 else b"\x00\x00\x00\x00"
                else:
                    src += b"\xff\xff\xff\xff"
                    rec += b"\xff\xff\xff\xff"
                    stk += b"\x00\x00\x00\x00"
        with tempfile.TemporaryDirectory() as td:
            p_src = os.path.join(td, "src.png")
            p_rec = os.path.join(td, "rec.png")
            p_stk = os.path.join(td, "stk.png")
            pngio.write_png(p_src, w, h, bytes(src))
            pngio.write_png(p_rec, w, h, bytes(rec))
            pngio.write_png(p_stk, w, h, bytes(stk))
            planes = D.PaintPlanes(p_src, p_rec, p_stk)
            summary = planes.full_paint_summary()
        self.assertEqual(summary["source_ink_px"], 4)
        self.assertEqual(summary["accepted_paint_px"], 4)
        self.assertEqual(summary["stroke_owned_source_ink_px"], 2)
        self.assertEqual(summary["fill_owned_source_ink_px"], 2)
        self.assertEqual(summary["lost_source_ink_px"], 0)
        self.assertEqual(summary["extra_paint_px"], 0)


class GradeParityAndRegressionControls(unittest.TestCase):
    def test_ledger_reproduces_all_existing_controls_and_strict_json(self):
        for name, (truth, geo, _exp) in C.controls().items():
            with self.subTest(control=name):
                sc = score_case(truth, geo, C.CASE)
                lg = D.build_line_ledger(truth, geo, C.CASE)
                self.assertEqual(lg["grade_metrics"], sc["metrics"])
                self.assertEqual(lg["grade_counts"], sc["counts"])
                self.assertEqual(len(lg["lines"]), len(sc["lines"]))
                for lr, sr in zip(lg["lines"], sc["lines"]):
                    self.assertEqual(lr["form"], sr["form"])
                    self.assertEqual(lr["two_anchor"], sr["two_anchor"])
                    self.assertEqual(lr["grader_paired_stroke_index"], sr.get("stroke_index"))
                json.dumps(lg, allow_nan=False)

    def test_synthetic_27_line_ledger_reproduces_grade_counts_and_class_partition(self):
        # Always-running 27-line fixture with the exact accepted-reference count structure:
        # 15 strict two-anchor + 8 one-seg present-not-strict + 2 multi-seg + 1 fill-only + 1 partial = 27.
        entities = []
        strokes = []
        regions = []
        y = 5.0
        # 15 strict passes
        for i in range(15):
            entities.append(C.t_line(f"pass-{i}", (10.0, y), (30.0, y)))
            strokes.append(C.line((10.0, y), (30.0, y)))
            y += 2.5
        # 8 one-seg present-not-strict (alternating overshoot endpoint fail and both-end pullback length fail)
        for i in range(8):
            entities.append(C.t_line(f"one-seg-{i}", (50.0, 5.0 + i * 3.0), (70.0, 5.0 + i * 3.0)))
            if i % 2 == 0:
                strokes.append(C.line((49.1, 5.0 + i * 3.0), (70.0, 5.0 + i * 3.0)))  # +0.9 overshoot -> endpoint
            else:
                strokes.append(C.line((50.4, 5.0 + i * 3.0), (69.6, 5.0 + i * 3.0)))  # -0.4 each -> length (-0.8)
        # 2 three-segment shoulders
        for i in range(2):
            yy = 35.0 + i * 6.0
            entities.append(C.t_line(f"multi-{i}", (50.0, yy), (50.0, yy + 3.0)))
            strokes.append(C.polyline([(49.8, yy), (50.0, yy + 0.4), (50.0, yy + 2.6), (50.2, yy + 3.0)]))
        # 1 filled-silhouette-only
        entities.append(C.t_line("fill-wall", (80.0, 10.0), (80.0, 16.0)))
        regions.append(C.region_rect(79.75, 10.0, 80.25, 16.0))
        # 1 partial
        entities.append(C.t_line("partial-cl", (50.0, 55.0), (80.0, 55.0)))
        strokes.append(C.line((55.0, 55.0), (75.0, 55.0)))  # 20/30 = 66.7% -> partial

        truth = C.truth(entities)
        geo = C.geo(strokes, regions=regions)
        sc = score_case(truth, geo, C.CASE)
        lg = D.build_line_ledger(truth, geo, C.CASE)
        self.assertEqual(lg["grade_metrics"], sc["metrics"])
        self.assertEqual(lg["grade_metrics"]["line_geometry_presence"]["numerator"], 25)
        self.assertEqual(lg["grade_metrics"]["line_geometry_presence"]["denominator"], 27)
        self.assertEqual(lg["grade_metrics"]["line_two_anchor"]["numerator"], 15)
        self.assertEqual(lg["grade_metrics"]["line_two_anchor"]["denominator"], 27)
        self.assertEqual(lg["grade_counts"]["line_forms"], {
            "two_anchor": 15,
            "present_not_two_anchor": 10,
            "filled_silhouette_only": 1,
            "partial": 1,
        })
        self.assertEqual(sum(lg["causal_class_counts"].values()), 27)
        self.assertEqual(lg["causal_class_counts"]["strict_pass"], 15)
        self.assertEqual(lg["causal_class_counts"]["multi_segment_short_shoulder"], 2)
        self.assertEqual(lg["causal_class_counts"]["filled_silhouette_short_wall"], 1)
        self.assertEqual(lg["first_failed_predicate_counts"]["segment_count"], 2)
        self.assertEqual(lg["first_failed_predicate_counts"]["filled_silhouette_only"], 1)
        # Lead diagnostic comparison uses lead-nearest stroke and keeps grader pairing separate
        lead_mock = {
            "revision": "control",
            "rows": [{
                "id": "one-seg-0",
                "nearest_single_L_stroke_index": 15,
                "endpoint_errors_mm": [0.9, 0.0],
                "signed_length_error_mm": 0.9,
                "angle_error_deg": 0.0,
                "failed_basic_checks": ["endpoint", "length"],
            }],
        }
        cmp_res = D.compare_lead_diagnostic(lg, lead_mock)
        self.assertEqual(cmp_res["confirmed_count"], 1)
        self.assertEqual(cmp_res["refuted_count"], 0)
        self.assertTrue(cmp_res["rows"][0]["lead_rule_reproduced"])
        self.assertTrue(cmp_res["rows"][0]["agrees_with_grader_best_covering"])
        md = D.format_ledger_markdown(lg)
        self.assertIn("one-seg-0", md)
        json.dumps(lg, allow_nan=False)

    def test_live_clean600_ledger_reproduces_accepted_grade_json_when_present(self):
        repo_root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
        gallery = os.path.normpath(os.path.join(repo_root, "..", "..", "coord", "artifacts", "accepted-cad-698096f-20261106"))
        trace_dir = os.path.join(repo_root, "_bench", "improve04", "traces", "clean-600")
        grade_path = os.path.join(gallery, "grade.json")
        truth_path = os.path.join(gallery, "truth.json")
        geo_path = os.path.join(trace_dir, "geometry.json")
        dxf_path = os.path.join(trace_dir, "recovered.dxf")
        if not all(os.path.exists(p) for p in (grade_path, truth_path, geo_path, dxf_path)):
            self.skipTest(
                "fresh checkout without _bench/improve04 evidence or accepted gallery: "
                "live clean-600 grade.json regression requires local _bench trace outputs"
            )

        acc = D.load_json(grade_path)
        truth = D.load_json(truth_path)
        geo = D.load_json(geo_path)
        with open(dxf_path, encoding="utf-8", errors="replace") as fh:
            dxf_text = fh.read()
        case = {
            "case_id": acc["case_id"],
            "dpi": acc["dpi"],
            "variant": acc["variant"],
            "page_mm": [truth["page"]["width_mm"], truth["page"]["height_mm"]],
            "pixel_size": [geo["width"], geo["height"]],
            "transform": "px = mm * dpi / 25.4",
        }
        reg = Registration(600.0 / 25.4, 600.0 / 25.4, 0.0, 0.0, method="declared")
        lg = D.build_line_ledger(truth, geo, case, reg=reg, dxf_text=dxf_text)

        self.assertEqual(lg["grade_metrics"], acc["metrics"])
        self.assertEqual(lg["grade_counts"], acc["counts"])
        self.assertEqual(lg["circles"], acc["circles"])
        self.assertEqual(lg["arcs"], acc["arcs"])
        self.assertEqual(len(lg["lines"]), len(acc["lines"]))
        for lr, ar in zip(lg["lines"], acc["lines"]):
            self.assertEqual(lr["id"], ar["id"])
            self.assertEqual(lr["form"], ar["form"])
            self.assertEqual(lr["two_anchor"], ar["two_anchor"])
            self.assertEqual(lr["geometry_present"], ar["geometry_present"])
            self.assertEqual(lr["grader_paired_stroke_index"], ar.get("stroke_index"))
        self.assertEqual(lg["causal_class_counts"], {
            "strict_pass": 15,
            "arc_tangent_overshoot": 3,
            "butt_corner_pullback_length": 2,
            "solid_attachment_overshoot": 2,
            "oblique_circle_termination_undershoot": 1,
            "multi_segment_short_shoulder": 2,
            "filled_silhouette_short_wall": 1,
            "partial_solid_buried_and_crossing_stub": 1,
        })
        json.dumps(lg, allow_nan=False)


class ReviewDefectRegressionControls(unittest.TestCase):
    """Controls targeting defects found in review of commit 1f57180."""

    def test_a_lead_row_compares_against_lead_nearest_when_inspected_differs(self):
        # Truth line L: (10, 20) -> (30, 20), length 20 mm.
        # S0: 2-segment polyline exactly matching L (inspected stroke, 0 endpoint/length err).
        # S1: 1-segment straight line overshooting End A by +0.9 mm (lead-nearest single stroke).
        truth = C.truth([C.t_line("L", (10.0, 20.0), (30.0, 20.0), width=0.7)])
        s0_poly = C.polyline([(10.0, 20.0), (20.0, 20.0), (30.0, 20.0)], width=0.7)
        s1_single = C.line((9.1, 20.0), (30.0, 20.0), width=0.7)
        lg = D.build_line_ledger(truth, C.geo([s0_poly, s1_single]), C.CASE)
        row = lg["lines"][0]
        self.assertEqual(row["inspected_stroke_index"], 0)
        self.assertEqual(row["grader_best_covering_stroke_index"], 0)
        self.assertEqual(row["lead_nearest_single_stroke_index"], 1)

        # Lead row reports S1's exact numbers (+0.9 mm overshoot -> endpoint, length).
        lead_matching_s1 = {
            "revision": "control-a",
            "rows": [{
                "id": "L",
                "nearest_single_L_stroke_index": 1,
                "endpoint_errors_mm": [0.9, 0.0],
                "signed_length_error_mm": 0.9,
                "angle_error_deg": 0.0,
                "failed_basic_checks": ["endpoint", "length"],
            }],
        }
        cmp_res = D.compare_lead_diagnostic(lg, lead_matching_s1)
        r = cmp_res["rows"][0]
        self.assertEqual(r["verdict"], "confirmed")
        self.assertTrue(r["lead_rule_reproduced"])
        self.assertTrue(r["lead_stroke_index_match"])
        self.assertTrue(r["checks_match"])
        self.assertAlmostEqual(r["full_signed_length_error_mm"], 0.9, places=6)
        self.assertAlmostEqual(r["max_endpoint_diff_mm"], 0.0, places=6)
        self.assertAlmostEqual(r["length_diff_mm"], 0.0, places=6)
        self.assertEqual(r["full_all_failed_predicates"], ["endpoint", "drawn_curve_extent", "length"])
        self.assertEqual(r["full_first_failed_predicate"], "endpoint")
        # Pairing agreement with grader is reported separately as False.
        self.assertFalse(r["agrees_with_grader_best_covering"])
        self.assertEqual(r["full_grader_best_covering_stroke_index"], 0)

        # Conversely, a lead row claiming S0's zero-error numbers for S1 must be refuted.
        lead_wrong_numbers = {
            "revision": "control-a-neg",
            "rows": [{
                "id": "L",
                "nearest_single_L_stroke_index": 1,
                "endpoint_errors_mm": [0.0, 0.0],
                "signed_length_error_mm": 0.0,
                "angle_error_deg": 0.0,
                "failed_basic_checks": [],
            }],
        }
        cmp_neg = D.compare_lead_diagnostic(lg, lead_wrong_numbers)
        self.assertEqual(cmp_neg["rows"][0]["verdict"], "refuted")
        self.assertFalse(cmp_neg["rows"][0]["lead_rule_reproduced"])

    def test_b_reproduced_lead_row_with_different_grader_best_covering_is_not_refuted(self):
        # Two 1-segment straight strokes for L (10, 20) -> (30, 20):
        # S0: (10.0, 20.0) -> (32.0, 20.0) covers 100% of truth (best covering), endpoint sum = 2.0 mm.
        # S1: (10.8, 20.0) -> (29.2, 20.0) covers < 100%, endpoint sum = 1.6 mm (lead-nearest).
        truth = C.truth([C.t_line("L", (10.0, 20.0), (30.0, 20.0), width=0.5)])
        s0 = C.line((10.0, 20.0), (32.0, 20.0), width=0.5)
        s1 = C.line((10.8, 20.0), (29.2, 20.0), width=0.5)
        lg = D.build_line_ledger(truth, C.geo([s0, s1]), C.CASE)
        row = lg["lines"][0]
        self.assertEqual(row["grader_best_covering_stroke_index"], 0)
        self.assertEqual(row["lead_nearest_single_stroke_index"], 1)

        lead_mock = {
            "revision": "control-b",
            "rows": [{
                "id": "L",
                "nearest_single_L_stroke_index": 1,
                "endpoint_errors_mm": [0.8, 0.8],
                "signed_length_error_mm": -1.6,
                "angle_error_deg": 0.0,
                "failed_basic_checks": ["endpoint", "length"],
            }],
        }
        cmp_res = D.compare_lead_diagnostic(lg, lead_mock)
        r = cmp_res["rows"][0]
        self.assertNotEqual(r["verdict"], "refuted")
        self.assertEqual(r["verdict"], "confirmed")
        self.assertTrue(r["lead_rule_reproduced"])
        self.assertFalse(r["agrees_with_grader_best_covering"])
        self.assertEqual(r["grader_pairing_verdict"], "differs_from_grader_best_covering")
        self.assertEqual(cmp_res["confirmed_count"], 1)
        self.assertEqual(cmp_res["refuted_count"], 0)
        self.assertEqual(cmp_res["grader_best_covering_agreement_count"], 0)
        self.assertEqual(cmp_res["grader_best_covering_disagreement_count"], 1)

    def test_c_lead_row_for_line_with_no_recovered_stroke_does_not_crash(self):
        # 1. Filled silhouette only with zero strokes in geometry (deltas and lead_deltas both None).
        truth_fill, geo_fill, _ = C.controls()["fill_only_vs_stroke"]
        lg_fill = D.build_line_ledger(truth_fill, geo_fill, C.CASE)
        fill_id = lg_fill["lines"][0]["id"]
        lead_fill = {
            "revision": "control-c-fill",
            "rows": [{
                "id": fill_id,
                "nearest_single_L_stroke_index": 0,
                "endpoint_errors_mm": [0.1, 0.1],
                "signed_length_error_mm": 0.0,
                "angle_error_deg": 0.0,
                "failed_basic_checks": [],
            }],
        }
        cmp_fill = D.compare_lead_diagnostic(lg_fill, lead_fill)
        rf = cmp_fill["rows"][0]
        self.assertEqual(rf["verdict"], "no_recovered_stroke")
        self.assertFalse(rf["lead_rule_reproduced"])
        self.assertFalse(rf["agrees_with_grader_best_covering"])
        self.assertEqual(cmp_fill["confirmed_count"], 0)
        self.assertEqual(cmp_fill["refuted_count"], 0)
        self.assertEqual(cmp_fill["non_comparable_count"], 1)

        # 2. Missing line with zero strokes in geometry.
        truth_miss = C.truth([C.t_line("missing-line", (10.0, 20.0), (30.0, 20.0))])
        lg_miss = D.build_line_ledger(truth_miss, C.geo([]), C.CASE)
        lead_miss = {
            "revision": "control-c-miss",
            "rows": [{
                "id": "missing-line",
                "nearest_single_L_stroke_index": 0,
                "endpoint_errors_mm": [0.5, 0.5],
                "signed_length_error_mm": 0.0,
                "angle_error_deg": 0.0,
                "failed_basic_checks": ["endpoint"],
            }],
        }
        cmp_miss = D.compare_lead_diagnostic(lg_miss, lead_miss)
        self.assertEqual(cmp_miss["rows"][0]["verdict"], "no_recovered_stroke")
        self.assertFalse(cmp_miss["rows"][0]["lead_rule_reproduced"])

        # 3. Filled silhouette line alongside another stroked line (row["deltas"] is None,
        # while row["lead_nearest_single_deltas"] exists from the unrelated stroke).
        truth_mix = C.truth([
            C.t_line("stroked", (10.0, 10.0), (30.0, 10.0)),
            C.t_line("fill-only", (10.0, 30.0), (30.0, 30.0)),
        ])
        geo_mix = C.geo(
            [C.line((10.0, 10.0), (30.0, 10.0))],
            regions=[C.region_rect(10.0, 29.75, 30.0, 30.25)],
        )
        lg_mix = D.build_line_ledger(truth_mix, geo_mix, C.CASE)
        self.assertIsNone(lg_mix["lines"][1]["deltas"])
        lead_mix = {
            "revision": "control-c-mix",
            "rows": [{
                "id": "fill-only",
                "nearest_single_L_stroke_index": 0,
                "endpoint_errors_mm": [20.0, 20.0],
                "signed_length_error_mm": 0.0,
                "angle_error_deg": 0.0,
                "failed_basic_checks": ["endpoint"],
            }],
        }
        cmp_mix = D.compare_lead_diagnostic(lg_mix, lead_mix)
        rm = cmp_mix["rows"][0]
        self.assertEqual(rm["verdict"], "confirmed")
        self.assertTrue(rm["lead_rule_reproduced"])
        self.assertFalse(rm["agrees_with_grader_best_covering"])
        self.assertEqual(rm["line_form"], "filled_silhouette_only")
        self.assertFalse(rm["has_recovered_stroke"])

        # 4. Present line with only a multi-segment stroke (no single-segment strokes in geo).
        truth_poly = C.truth([C.t_line("poly-only", (10.0, 20.0), (30.0, 20.0))])
        geo_poly = C.geo([C.polyline([(10.0, 20.0), (20.0, 20.0), (30.0, 20.0)])])
        lg_poly = D.build_line_ledger(truth_poly, geo_poly, C.CASE)
        lead_poly = {
            "revision": "control-c-poly",
            "rows": [{
                "id": "poly-only",
                "nearest_single_L_stroke_index": 0,
                "endpoint_errors_mm": [0.0, 0.0],
                "signed_length_error_mm": 0.0,
                "angle_error_deg": 0.0,
                "failed_basic_checks": [],
            }],
        }
        cmp_poly = D.compare_lead_diagnostic(lg_poly, lead_poly)
        self.assertEqual(cmp_poly["rows"][0]["verdict"], "no_single_segment_stroke")
        self.assertFalse(cmp_poly["rows"][0]["lead_rule_reproduced"])
        json.dumps([cmp_fill, cmp_miss, cmp_mix, cmp_poly], allow_nan=False)

    def test_d_empty_segment_stroke_before_displaced_candidate_resolves_right_stroke(self):
        # Two close parallel truth lines competing for one candidate stroke at raw index 1,
        # preceded by an empty-segment stroke at raw index 0 (skipped by grade.build_strokes).
        truth = C.truth([
            C.t_line("L1", (10.0, 20.0), (50.0, 20.0)),
            C.t_line("L2", (10.0, 20.25), (50.0, 20.25)),
        ])
        empty_stroke = {"segments": [], "width": 0.5, "closed": False}
        cand_stroke = C.line((10.0, 20.05), (50.0, 20.05), width=0.5)
        decoy_stroke = C.line((10.0, 50.0), (50.0, 50.0), width=0.5)

        # Case 1: Only [empty, cand] -> old strokes[1] raised IndexError.
        lg_short = D.build_line_ledger(truth, C.geo([empty_stroke, cand_stroke]), C.CASE)
        r1_s, r2_s = lg_short["lines"]
        self.assertEqual(r1_s["grader_paired_stroke_index"], 1)
        self.assertIsNone(r2_s["grader_paired_stroke_index"])
        self.assertEqual(r2_s["inspected_stroke_source"], "bipartite_displaced_candidate")
        self.assertEqual(r2_s["inspected_stroke_index"], 1)
        self.assertEqual(r2_s["first_failed_predicate"], "bipartite_unmatched")
        self.assertAlmostEqual(r2_s["deltas"]["end_a"]["across_mm"], -0.20, places=6)

        # Case 2: [empty, cand, decoy] -> old strokes[1] silently resolved decoy (raw index 2).
        lg_decoy = D.build_line_ledger(truth, C.geo([empty_stroke, cand_stroke, decoy_stroke]), C.CASE)
        r1_d, r2_d = lg_decoy["lines"]
        self.assertEqual(r1_d["grader_paired_stroke_index"], 1)
        self.assertEqual(r2_d["inspected_stroke_source"], "bipartite_displaced_candidate")
        self.assertEqual(r2_d["inspected_stroke_index"], 1)
        self.assertAlmostEqual(r2_d["deltas"]["end_a"]["across_mm"], -0.20, places=6)

    def test_e_missing_renderer_metadata_reported_as_unverified(self):
        truth = C.truth([C.t_line("L", (10.0, 20.0), (30.0, 20.0))])
        truth["page"] = {"width_mm": 100.0, "height_mm": 75.0}
        reg = Registration(600.0 / 25.4, 600.0 / 25.4, 0.0, 0.0, method="declared")
        svg_text = (
            '<?xml version="1.0" encoding="UTF-8"?>\n'
            '<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="75mm" viewBox="0 0 100 75"/>\n'
        )
        with tempfile.TemporaryDirectory() as td:
            svg_path = os.path.join(td, "ref.svg")
            with open(svg_path, "w", encoding="utf-8") as fh:
                fh.write(svg_text)

            # 1. Case manifest without renderer metadata -> must NOT invent cairosvg 2.9.1.
            manifest_no_renderer = {
                "case_id": "no-renderer-600",
                "dpi": 600,
                "image": {"width_px": 2362, "height_px": 1772},
            }
            rep_missing = D.verify_renderer_registration(
                truth, manifest_no_renderer, reference_svg=svg_path, reg_used=reg
            )
            rv_missing = rep_missing["rounded_viewport_meet"]
            self.assertFalse(rv_missing["renderer_verified"])
            self.assertTrue(rv_missing["hypothetical"])
            self.assertEqual(rv_missing["method"], "hypothetical_rounded_viewport_meet")
            self.assertNotIn("cairosvg", rv_missing["method"].lower())
            self.assertIsNone(rv_missing["renderer"])
            self.assertTrue(rv_missing.get("unverified_reason"))

            # Verify Markdown output also labels it hypothetical/unverified.
            case_600 = {
                "case_id": "no-renderer-600",
                "dpi": 600,
                "page_mm": [100.0, 75.0],
                "pixel_size": [2362, 1772],
                "transform": "px = mm * dpi / 25.4",
            }
            geo_600 = {"width": 2362, "height": 1772, "strokes": [], "regions": []}
            lg = D.build_line_ledger(
                truth, geo_600, case_600, reg=reg,
                case_manifest=manifest_no_renderer, reference_svg=svg_path,
            )
            md = D.format_ledger_markdown(lg)
            self.assertIn("hypothetical", md.lower())
            self.assertIn("unverified", md.lower())
            self.assertNotIn("cairosvg_2.9.1", md.lower())

            # 2. Unsupported renderer in manifest -> also hypothetical and unverified.
            manifest_other = {
                "case_id": "other-renderer-600",
                "dpi": 600,
                "image": {"width_px": 2362, "height_px": 1772},
                "renderer": {"name": "Inkscape", "version": "1.3"},
            }
            rep_other = D.verify_renderer_registration(
                truth, manifest_other, reference_svg=svg_path, reg_used=reg
            )
            rv_other = rep_other["rounded_viewport_meet"]
            self.assertFalse(rv_other["renderer_verified"])
            self.assertTrue(rv_other["hypothetical"])
            self.assertEqual(rv_other["method"], "hypothetical_rounded_viewport_meet")

            # 3. Manifest explicitly recording CairoSVG 2.9.1 + valid SVG -> verified.
            manifest_cairo = {
                "case_id": "cairo-600",
                "dpi": 600,
                "image": {"width_px": 2362, "height_px": 1772},
                "renderer": {"name": "CairoSVG", "version": "2.9.1"},
            }
            rep_cairo = D.verify_renderer_registration(
                truth, manifest_cairo, reference_svg=svg_path, reg_used=reg
            )
            rv_cairo = rep_cairo["rounded_viewport_meet"]
            self.assertTrue(rv_cairo["renderer_verified"])
            self.assertFalse(rv_cairo["hypothetical"])
            self.assertEqual(rv_cairo["method"], "cairosvg_2.9.1_rounded_viewport_meet")
            json.dumps([rep_missing, rep_other, rep_cairo], allow_nan=False)


if __name__ == "__main__":
    unittest.main()
