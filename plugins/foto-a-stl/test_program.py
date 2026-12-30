"""python plugins/foto-a-stl/test_program.py — the parts that need no graphics card.

Needs: pip install manifold3d==4.0.0 trimesh==5.2.6 numpy scipy scikit-image pillow
"""
import json, os, tempfile, unittest
from unittest import mock

import numpy as np
from PIL import Image
from skimage import measure

import program

N = 128
X, Y, Z = np.meshgrid(*[np.linspace(-1, 1, N)] * 3, indexing="ij")


def ball(x, y, z, r):
    return r - np.sqrt((X - x) ** 2 + (Y - y) ** 2 + (Z - z) ** 2)


def box(x, y, z, a, b, c):
    return np.minimum(np.minimum(a - abs(X - x), b - abs(Y - y)), c - abs(Z - z))


def mesh(field):
    """As the model gives it: a surface out of a grid, with y up."""
    v, f, _, _ = measure.marching_cubes(field.astype(np.float32), 0)
    return v / (N - 1) * 2 - 1, f


class Piece(unittest.TestCase):
    def make(self, field, height=80, flat=True, flip=False):
        v, f = mesh(field)
        body, report = program.solid(v, f[:, ::-1] if flip else f, height, flat)
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "x.stl")
            self.assertTrue(program.save(body, path), "the file is not closed")
            size = os.path.getsize(path)
            import trimesh
            again = trimesh.load(path)
            self.assertTrue(again.is_watertight and again.is_winding_consistent and again.volume > 0)
        self.assertEqual(size, 84 + 50 * report["triangles"])
        self.assertAlmostEqual(report["size_mm"][2], height, delta=0.11)
        x0, y0, z0, x1, y1, z1 = body.bounding_box()
        self.assertAlmostEqual(z0, 0, places=3)
        self.assertAlmostEqual(x0 + x1, 0, delta=0.05)
        return body, report

    def test_without_hollows_nor_crumbs_and_flat_below(self):
        whole = ball(0, 0, 0, 0.7)
        hollow = np.minimum(whole, -ball(0, 0, 0, 0.4))
        _, a = self.make(whole)
        _, b = self.make(np.maximum(hollow, ball(0.9, 0.9, 0.9, 0.05)))
        self.assertEqual((a["parts"], a["notes"]), (1, []))
        self.assertAlmostEqual(a["volume_cm3"], b["volume_cm3"], delta=a["volume_cm3"] * 0.01)
        self.assertGreater(a["base_mm2"], 500)
        self.assertLess(self.make(whole, flat=False)[1]["base_mm2"], 100)

    def test_y_is_up_and_the_front_stays_in_front(self):
        # Tall in y, and something sticking out to the front (z of the model).
        body, r = self.make(np.maximum(box(0, 0, 0, 0.3, 0.8, 0.3), box(0, 0.6, 0.5, 0.1, 0.1, 0.3)), flat=False)
        self.assertGreater(r["size_mm"][2], r["size_mm"][0] * 2)
        low = body.trim_by_plane((0, 0, -1), -20).bounding_box()
        self.assertGreater(low[1] + low[4], 5, "what sticks out should be towards -y")

    def test_a_tilted_piece_is_set_down(self):
        # A cup on its saucer, as it comes from a photo taken from 40 degrees above.
        c, s = np.cos(np.radians(40)), np.sin(np.radians(40))
        up, away = Y * c + Z * s, np.hypot(X, Z * c - Y * s)
        cup = np.maximum(np.minimum(0.06 - abs(up + 0.4), 0.75 - away), np.minimum(0.4 - abs(up), 0.35 - away))
        body, r = self.make(cup, height=40)
        self.assertEqual(r["notes"], ["turned"])
        self.assertGreater(r["base_mm2"], 0.8 * np.pi * (r["size_mm"][0] / 2) ** 2)
        self.assertAlmostEqual(r["size_mm"][0], r["size_mm"][1], delta=1)

    def test_what_stands_is_not_turned(self):
        # A figure with its arms open: its flattest side is the back, but it stands on its feet.
        figure = np.maximum.reduce([box(0, 0.1, 0, 0.2, 0.45, 0.12), box(0, 0.35, 0, 0.7, 0.07, 0.07), ball(0, 0.7, 0, 0.2),
                                    box(-0.12, -0.6, 0.03, 0.07, 0.3, 0.15), box(0.12, -0.6, 0.03, 0.07, 0.3, 0.15)])
        _, r = self.make(figure)
        self.assertNotIn("turned", r["notes"])
        self.assertGreater(r["size_mm"][2], r["size_mm"][1] * 3)

    def test_walls_that_touch_do_not_share_an_edge(self):
        cube = np.array([[x, y, z] for x in (0, 1) for y in (0, 1) for z in (0, 1)], np.float32)
        faces = np.array([[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1], [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]])
        corners = program.apart(np.concatenate([cube, cube + np.float32([1, 1, 0])]), np.concatenate([faces, faces + 8]))
        _, ids = np.unique(corners.reshape(-1, 3), axis=0, return_inverse=True)
        t = ids.reshape(-1, 3)
        _, times = np.unique(np.sort(np.concatenate([t[:, :2], t[:, 1:], t[:, ::2]]), 1), axis=0, return_counts=True)
        self.assertEqual(set(times), {2})

    def test_inside_out(self):
        self.assertGreater(self.make(ball(0, 0, 0, 0.7), flip=True)[1]["volume_cm3"], 100)

    def test_warns(self):
        plate = np.maximum(box(0, 0, 0, 0.6, 0.6, 0.03), box(0, -0.6, 0, 0.6, 0.05, 0.3))
        self.assertIn("thin", self.make(plate, height=12)[1]["notes"])
        self.assertEqual(self.make(plate, height=200)[1]["notes"], [])
        two = np.maximum(ball(-0.5, 0, 0, 0.35), ball(0.5, 0, 0, 0.35))
        self.assertEqual(self.make(two)[1]["parts"], 2)
        self.assertIn("parts", self.make(two)[1]["notes"])
        self.assertIn("base", self.make(ball(0, 0, 0, 0.7), flat=False)[1]["notes"])

    def test_an_open_surface_is_not_passed_as_good(self):
        v, f = mesh(ball(0, 0, 0, 0.7))
        with self.assertRaisesRegex(program.Problem, "no_shape"):
            program.solid(v, f[50:], 80, True)

    def test_the_check_of_the_file_sees_a_hole(self):
        body, _ = self.make(ball(0, 0, 0, 0.7))
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "x.stl")
            program.save(body, path)
            with open(path, "r+b") as f:
                f.truncate(os.path.getsize(path) - 50)
            self.assertFalse(program.closed(path))


class BinarySTL(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = os.path.join(folder.name, "mesh.stl")
        self.vertices = np.array([[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]], dtype=np.float32)
        self.faces = np.array([[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]])
        self.tetra = self.vertices[self.faces]

    def check(self, triangles, count=None, extra=b"", normal=0):
        data = np.zeros(len(triangles), dtype=program.STL_FACE)
        data["corners"] = triangles
        data["normal"] = normal
        with open(self.path, "wb") as f:
            f.write(bytes(80))
            f.write((len(triangles) if count is None else count).to_bytes(4, "little"))
            f.write(data.tobytes() + extra)
        return program.closed(self.path)

    def test_three_or_more_faces_on_one_edge_are_invalid(self):
        self.assertTrue(self.check(self.tetra))
        self.assertTrue(self.check(np.concatenate([self.tetra, self.tetra + 3])))
        # Rotate by 180 degrees around X: both tetrahedra share only the X edge.
        other = self.tetra * [1, -1, -1]
        self.assertFalse(self.check(np.concatenate([self.tetra, other])))
        wrong = self.tetra.copy()
        wrong[0] = wrong[0, ::-1]
        self.assertFalse(self.check(wrong))

    def test_header_must_match_the_actual_file(self):
        for count in (0, 3, 5, 2**32 - 1):
            self.assertFalse(self.check(self.tetra, count=count))
        self.assertFalse(self.check(self.tetra, extra=b"trailing"))
        self.assertFalse(self.check(self.tetra[:0]))
        with open(self.path, "wb") as f:
            f.write(b"short")
        self.assertFalse(program.closed(self.path))

    def test_no_nonfinite_values(self):
        for number in (np.nan, np.inf, -np.inf):
            v = self.vertices.copy()
            v[0, 0] = number
            self.assertFalse(self.check(v[self.faces]))
            self.assertFalse(self.check(self.tetra, normal=number))

    def test_no_degenerate_or_coincident_triangles(self):
        for point in ([0, 0, 0], [2, 0, 0], [2, 2, 0]):
            v = self.vertices.copy()
            v[3] = point
            self.assertFalse(self.check(v[self.faces]))
        self.assertFalse(self.check(np.concatenate([self.tetra, np.zeros((1, 3, 3))])))
        face = self.tetra[0] + 3
        self.assertFalse(self.check(np.concatenate([self.tetra, [face, face[::-1]]])))


class Photo(unittest.TestCase):
    def cut(self, image, mask=None, **save):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "x." + save.pop("kind", "png"))
            image.save(path, **save)
            with mock.patch.object(program, "segment", lambda photo: mask(photo)):
                return np.asarray(program.cut_out(path))

    def test_centres_the_object_on_white(self):
        photo = np.full((300, 500, 3), (40, 90, 40), np.uint8)
        photo[50:250, 100:150] = (200, 30, 30)
        photo[10:12, 480:482] = (200, 30, 30)  # something small at the back
        got = self.cut(Image.fromarray(photo), lambda p: (np.asarray(p)[..., 0] > 150).astype(np.float32))
        self.assertEqual(got.shape, (240, 240, 3))
        ys, xs = np.nonzero(got[..., 1] < 128)
        self.assertEqual((ys.min(), ys.max(), xs.min(), xs.max()), (20, 219, 95, 144))
        self.assertTrue((got[:15] == 255).all())

    def test_a_photo_from_a_phone_comes_upright(self):
        photo = Image.fromarray(np.full((100, 300, 3), 200, np.uint8))
        exif = Image.Exif()
        exif[0x0112] = 6  # turned by the camera
        got = self.cut(photo, lambda p: np.full(p.size[::-1], 1.0) if p.size == (100, 300) else self.fail(str(p.size)),
                       kind="jpg", exif=exif)
        self.assertEqual(got.shape[0], 360)

    def test_uses_the_cut_out_it_brings(self):
        photo = np.zeros((200, 200, 4), np.uint8)
        photo[50:150, 50:150] = (10, 20, 30, 255)
        got = self.cut(Image.fromarray(photo), lambda p: self.fail("it was already cut out"))
        self.assertEqual(tuple(got[60, 60]), (10, 20, 30))

    def test_nothing_in_the_photo(self):
        with self.assertRaisesRegex(program.Problem, "no_object"):
            self.cut(Image.new("RGB", (100, 100)), lambda p: np.zeros(p.size[::-1]))


class Manifest(unittest.TestCase):
    def test_every_word_the_program_says_has_its_text(self):
        here = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(here, "plugin.json"), encoding="utf-8") as f:
            m = json.load(f)
        with open(os.path.join(here, "program.py"), encoding="utf-8") as f:
            code = f.read()
        for lang in ("es", "en"):
            self.assertEqual(set(m[lang]["errors"]), {"no_object", "no_shape"})
            self.assertEqual(set(m[lang]["notes"]), {"turned", "parts", "thin", "base"})
            for step in m[lang]["steps"]:
                self.assertIn('step="%s"' % step, code)
        self.assertEqual(len({f["path"] for f in m["files"]}), len(m["files"]))


if __name__ == "__main__":
    unittest.main()
