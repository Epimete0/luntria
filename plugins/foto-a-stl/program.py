"""Photo to a solid piece ready to print. Runs on the machine, inside the folder of its job.

  in/<photo>       what the user sent
  job.json         {"input", "options"}
  out/pieza.stl    the piece, in millimetres, standing on z = 0
  out/report.json  its measures and what to look at before printing

It says how it goes with lines that start with "@@step ".
"""
import importlib, json, os, sys

import numpy as np

HOME = os.environ.get("FRAGUA_PLUGIN", "")
NOZZLE = 0.4  # mm
STL_FACE = np.dtype([("normal", "<f4", 3), ("corners", "<f4", (3, 3)), ("extra", "<u2")])


class Problem(Exception):
    """Something the user can solve; its text is a key of "errors" in plugin.json."""


def say(**what):
    print("@@step " + json.dumps(what), flush=True)


# --- the photo -----------------------------------------------------------------------

def cut_out(path):
    """The object alone, centred on white."""
    from PIL import Image, ImageOps
    from scipy import ndimage

    photo = ImageOps.exif_transpose(Image.open(path)).convert("RGBA")  # phones save them turned
    photo.thumbnail((2000, 2000))
    mask = np.asarray(photo)[..., 3] / 255
    if (mask < 0.5).mean() < 0.01:  # it does not come cut out already
        mask = segment(photo.convert("RGB"))
    parts, n = ndimage.label(mask > 0.5)
    sizes = np.bincount(parts.ravel(), minlength=2)[1:]
    if n == 0 or sizes.max() < 0.01 * mask.size:
        raise Problem("no_object")
    keep = np.isin(parts, 1 + np.flatnonzero(sizes >= sizes.max() * 0.1))
    alpha = np.where(ndimage.binary_dilation(keep, iterations=2), mask, 0)[..., None]
    ys, xs = np.nonzero(keep)
    box = slice(ys.min(), ys.max() + 1), slice(xs.min(), xs.max() + 1)
    flat = (np.asarray(photo)[..., :3] * alpha + 255 * (1 - alpha))[box].round().astype(np.uint8)
    h, w = flat.shape[:2]
    side = int(max(h, w) * 1.2)
    square = Image.new("RGB", (side, side), "white")
    square.paste(Image.fromarray(flat), ((side - w) // 2, (side - h) // 2))
    return square


def segment(photo):
    """How much each point belongs to the object, from 0 to 1."""
    import types

    import torch
    from PIL import Image
    from safetensors.torch import load_file

    # The model asks for kornia, which may not be on the machine, but only uses it to be trained. The fake one
    # goes away at once: other libraries look for the real one.
    sys.path.insert(0, HOME)
    fake = {name: types.ModuleType(name) for name in ("kornia", "kornia.filters")}
    fake["kornia.filters"].laplacian = None
    sys.modules.update(fake)
    from cut.birefnet import BiRefNet
    for name in fake:
        del sys.modules[name]

    where = "cuda" if torch.cuda.is_available() else "cpu"
    net = BiRefNet(bb_pretrained=False)
    net.load_state_dict(load_file(os.path.join(HOME, "cut", "model.safetensors")))
    net.eval().to(where)
    x = np.asarray(photo.resize((1024, 1024), Image.Resampling.LANCZOS), np.float32) / 255
    x = (x - np.float32([0.485, 0.456, 0.406])) / np.float32([0.229, 0.224, 0.225])
    with torch.no_grad():
        y = net(torch.from_numpy(x.transpose(2, 0, 1)[None]).to(where))[-1].sigmoid().squeeze().float().cpu().numpy()
    del net
    torch.cuda.empty_cache()  # the shape needs the room
    return np.asarray(Image.fromarray(y).resize(photo.size, Image.Resampling.BILINEAR)).clip(0, 1)


# --- the shape -----------------------------------------------------------------------

def adapt():
    """TripoSG was written for older libraries than the ones of the machine: puts back what it misses."""
    import torch
    from diffusers.models import normalization

    if not hasattr(normalization, "LayerNorm"):
        normalization.LayerNorm = torch.nn.LayerNorm
    # Diffusers no longer opens the parts of a model whose code has not been imported before.
    for part in ("schedulers.scheduling_rectified_flow", "models.transformers", "models.autoencoders"):
        importlib.import_module("triposg." + part)


def shape(image, seed, steps=50):
    """Points and triangles of a closed surface, with y up."""
    say(step="open")
    sys.path.insert(0, os.path.join(HOME, "source"))
    import torch
    adapt()
    from triposg.pipelines import pipeline_triposg as t

    pipe = t.TripoSGPipeline.from_pretrained(os.path.join(HOME, "weights"), torch_dtype=torch.float16)
    pipe.to("cuda", torch.float16)  # again: loading leaves its fixed tables in the other precision
    pipe.set_progress_bar_config(disable=True)
    extract = t.hierarchical_extract_geometry

    def surface(field, *args, **kw):
        # The last step asks for some 20 million points in two goes, without a word: tell how it goes.
        def told(x, seen=[0]):
            seen[0] += 1
            say(step="surface", progress=0.0 if seen[0] == 1 else 0.6)
            return field(x)
        return extract(told, *args, **kw)
    t.hierarchical_extract_geometry = surface

    def one_more(_pipe, i, _t, _kw):
        say(step="shape", progress=(i + 1) / steps)
        return {}
    say(step="shape", progress=0.0)
    vertices, faces = pipe(image=image, generator=torch.Generator("cuda").manual_seed(seed), num_inference_steps=steps,
                           callback_on_step_end=one_more).samples[0]
    if vertices is None or not len(faces):
        raise Problem("no_shape")
    return vertices, faces


# --- the piece -----------------------------------------------------------------------

def solid(vertices, faces, height, flat):
    """A closed piece of that height in mm, standing on z = 0, and what to know before printing it."""
    import manifold3d as m

    x, y, z = np.asarray(vertices, np.float32).T
    points, faces = np.stack([x, -z, y], 1), np.asarray(faces, np.int64)  # z up, looking to the front
    try:
        shells = [m.Manifold(m.Mesh(points[used].copy(), new.astype(np.uint32))) for used, new in outsides(points, faces)]
        body = m.Manifold.batch_boolean(shells, m.OpType.Add)
        return finish(body, height, flat)
    except m.ManifoldError:
        raise Problem("no_shape")


def outsides(points, faces):
    """The separate surfaces that enclose something, without crumbs. A hollow inside has negative volume:
    it only traps material, so it goes too."""
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components

    n = len(points)
    ends = np.concatenate([faces[:, :2], faces[:, 1:]])
    _, which = connected_components(coo_matrix((np.ones(len(ends), bool), (ends[:, 0], ends[:, 1])), (n, n)), directed=False)
    which = which[faces[:, 0]]
    a, b, c = (points[faces[:, i]].astype(np.float64) for i in range(3))
    volume = np.bincount(which, np.einsum("ij,ij->i", a, np.cross(b, c)) / 6)
    if volume[np.abs(volume).argmax()] < 0:  # the whole thing came inside out
        volume, faces = -volume, faces[:, ::-1]
    for i in np.flatnonzero(volume > volume.max() * 0.01):
        used, new = np.unique(faces[which == i], return_inverse=True)
        yield used, new.reshape(-1, 3)


def lay(body, most=60):
    """Sets it down on the face it would rest on, if that is not already below. The shape comes as the camera
    saw it, so from a photo taken from above it comes tilted. Returns it with the degrees it was turned."""
    def faces(b):
        mesh = b.to_mesh()
        corners = np.asarray(mesh.vert_properties, np.float64)[:, :3][np.asarray(mesh.tri_verts)]
        normal = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
        length = np.linalg.norm(normal, axis=1)
        return corners.mean(1), normal / np.where(length > 0, length, 1)[:, None], length / 2

    centre, normal, area = faces(body)
    size = np.ptp(centre, axis=0).max()

    def under(way):
        """The faces that would touch the ground if `way` were down."""
        reach = centre @ way
        return (normal @ way > 0.94) & (reach > reach.max() - 0.015 * size)
    down = np.array([0.0, 0.0, -1.0])
    _, sides, big = faces(body.hull())
    near = sides @ down > np.cos(np.radians(most))
    sides, big, ways = sides[near], big[near], []
    while len(big) and len(ways) < 12:  # its flattest sides, from the largest
        alike = sides @ sides[big.argmax()] > 0.995
        ways.append((sides[alike] * big[alike, None]).sum(0))
        sides, big = sides[~alike], big[~alike]
    best, most_area = down, area[under(down)].sum() * 1.3  # it has to be worth it
    for way in ways:
        way = way / np.linalg.norm(way)
        for _ in range(3):  # each time closer to what really touches
            touching = under(way)
            if area[touching].sum() > most_area and way @ down > np.cos(np.radians(most)):
                best, most_area = way, area[touching].sum()
            if not touching.any():
                break
            way = (normal[touching] * area[touching, None]).sum(0)
            way = way / np.linalg.norm(way)
    axis, cos = np.cross(best, down), best @ down
    x, y, z = axis
    k = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    turn = np.eye(3) + k + k @ k / (1 + cos)
    return body.transform(np.hstack([turn, np.zeros((3, 1))])), float(np.degrees(np.arccos(min(1.0, cos))))


def finish(body, height, flat):
    import manifold3d as m

    body, turned = lay(body)

    def stand(b):
        """At its height, centred, on z = 0."""
        x0, y0, z0, x1, y1, z1 = b.bounding_box()
        k = height / (z1 - z0)
        return b.translate((-(x0 + x1) / 2, -(y0 + y1) / 2, -z0)).scale((k, k, k))
    body = stand(stand(body).simplify(min(0.05, height / 1500)))  # finer than what a printer can do
    shadow = body.project().area()

    def touches(b):
        return b.slice(min(0.1, height / 1000)).area()
    if flat:
        # The least that has to be cut for it to stand on something.
        for cut in (0.005, 0.01, 0.015, 0.02, 0.03):
            low = body.trim_by_plane((0, 0, 1), height * cut)
            if low.is_empty():
                break
            base = low.slice(height * cut + 1e-3).area()
            if base >= shadow * 0.15 or cut == 0.03:
                body = stand(low)
                break
    if body.status() != m.Error.NoError or body.is_empty() or body.volume() <= 0:
        raise Problem("no_shape")

    parts, base = len([p for p in body.decompose() if p.volume() > 0]), touches(body)
    thin = thin_share(body, height)
    x0, y0, z0, x1, y1, z1 = body.bounding_box()
    notes = [k for k, yes in (("turned", turned > 5), ("parts", parts > 1), ("thin", thin > 0.02), ("base", base < shadow * 0.05)) if yes]
    report = {"size_mm": [round(v, 1) for v in (x1 - x0, y1 - y0, z1 - z0)], "volume_cm3": round(body.volume() / 1000, 2),
              "triangles": body.num_tri(), "parts": parts, "base_mm2": round(base, 1), "thin": round(thin, 3), "notes": notes}
    return body, report


def thin_share(body, height, layers=40):
    """How much of it a nozzle could not lay as a wall of two lines, seen layer by layer as a slicer does."""
    whole = lost = 0.0
    for i in range(layers):
        cut = body.slice(height * (i + 0.5) / layers)
        area = cut.area()
        if area > 0:
            whole += area
            lost += max(0.0, area - cut.offset(-NOZZLE).offset(NOZZLE).area())
    return lost / whole if whole else 1.0


def save(body, path):
    """Writes a binary STL and reads it back: what counts is that the file is closed, not that the memory was."""
    mesh = body.to_mesh()
    corners = apart(np.asarray(mesh.vert_properties, np.float32)[:, :3], np.asarray(mesh.tri_verts, np.int64))
    normal = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    length = np.linalg.norm(normal, axis=1, keepdims=True)
    data = np.zeros(len(corners), dtype=STL_FACE)
    data["normal"], data["corners"] = normal / np.where(length > 0, length, 1), corners
    with open(path, "wb") as f:
        f.write(b"Fragua".ljust(80, b" "))
        f.write(len(data).to_bytes(4, "little"))
        f.write(data.tobytes())
    return closed(path)


def apart(points, faces):
    """The corners of each triangle. A file has only positions, so two walls that touch would share their edge,
    and some slicers complain: they move away from each other some thousandths of a millimetre."""
    for step in (0.002, 0.004, 0.008, 0.016):
        _, spot, many = np.unique(points, axis=0, return_inverse=True, return_counts=True)
        shared = many[spot.ravel()] > 1
        if not shared.any():
            break
        corners = points[faces]
        normal = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
        out = np.zeros_like(points)
        for i in range(3):
            np.add.at(out, faces[:, i], normal)
        length = np.linalg.norm(out, axis=1, keepdims=True)
        points = np.where(shared[:, None], points - step * out / np.where(length > 0, length, 1), points).astype(np.float32)
    return points[faces]


def closed(path):
    """Validate the binary STL, including exact incidence and orientation of the edges on disk."""
    with open(path, "rb") as f:
        header = f.read(84)
        count = int.from_bytes(header[80:], "little")
        if count < 4 or os.fstat(f.fileno()).st_size != 84 + count * STL_FACE.itemsize:
            return False
        data = np.fromfile(f, dtype=STL_FACE, count=count)
    if len(data) != count or not np.isfinite(data["normal"]).all() or not np.isfinite(data["corners"]).all():
        return False
    # Test the vertices actually stored in the file. A repeated point or three
    # collinear corners make a zero-area face, even if all other faces are valid.
    a, b, c = data["corners"].astype(np.float64).transpose(1, 0, 2)
    area = np.cross(b - a, c - a)
    if not area.any(axis=1).all() or not np.einsum("ij,ij->", a - a[0], area):
        return False
    _, ids = np.unique(data["corners"].reshape(-1, 3), axis=0, return_inverse=True)
    t = ids.reshape(-1, 3).astype(np.int64)
    if len(np.unique(np.sort(t, axis=1), axis=0)) != count:
        return False
    size = int(t.max()) + 1
    there = np.concatenate([t[:, a] * size + t[:, b] for a, b in ((0, 1), (1, 2), (2, 0))])
    back = np.concatenate([t[:, b] * size + t[:, a] for a, b in ((0, 1), (1, 2), (2, 0))])
    there.sort()
    back.sort()
    # Equality alone still permits four faces sharing the same edge.
    return bool(np.array_equal(there, back) and not np.any(there[1:] == there[:-1]))


def main():
    with open("job.json") as f:
        job = json.load(f)
    options = job["options"]
    say(step="cut")
    image = cut_out(os.path.join("in", job["input"]))
    image.save(os.path.join("out", "recorte.png"))
    vertices, faces = shape(image, int(options["attempt"]))
    say(step="solid")
    body, report = solid(vertices, faces, float(options["height_mm"]), bool(options["flat"]))
    report["closed"] = save(body, os.path.join("out", "pieza.stl"))
    if not report["closed"]:
        raise Problem("no_shape")
    with open(os.path.join("out", "report.json"), "w") as f:
        json.dump(report, f)


if __name__ == "__main__":
    try:
        main()
    except Problem as e:
        say(error=str(e))
        sys.exit(1)
