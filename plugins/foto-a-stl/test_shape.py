"""python plugins/foto-a-stl/test_shape.py — does TripoSG still work with the libraries that Colab has today?

Its own code and settings, with tiny models that know nothing, so it needs no graphics card and downloads 100 KB.
Colab changes its libraries often: install the same versions first (`pip list` on a machine tells them), and
  pip install torch --index-url https://download.pytorch.org/whl/cpu
  pip install diffusers transformers peft einops omegaconf typeguard opencv-python-headless scikit-image trimesh jaxtyping
"""
import json, os, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..", "..", "remote")]
import engine, program

BIG = 1_000_000


def main(home):
    with open(os.path.join(HERE, "plugin.json"), encoding="utf-8") as f:
        files = [f for f in json.load(f)["files"] if f["bytes"] < BIG and not f["path"].startswith("cut/")]
    for file in files:
        engine.fetch(file["url"], os.path.join(home, file["path"]), file["sha256"])

    import torch
    from PIL import Image
    sys.path.insert(0, os.path.join(home, "source"))
    program.adapt()
    from transformers import Dinov2Config, Dinov2Model
    from triposg.models.autoencoders import TripoSGVAEModel
    from triposg.models.transformers import TripoSGDiTModel
    from triposg.pipelines import pipeline_triposg as t

    def tiny(part, make, **less):
        where = os.path.join(home, "weights", part)
        with open(os.path.join(where, "config.json")) as f:
            make({k: v for k, v in dict(json.load(f), **less).items() if v is not None}).save_pretrained(where)
    tiny("transformer", TripoSGDiTModel.from_config, num_layers=1)
    tiny("vae", TripoSGVAEModel.from_config, num_layers_decoder=1, num_layers_encoder=1)
    tiny("image_encoder_dinov2", lambda c: Dinov2Model(Dinov2Config(**c)), num_hidden_layers=1,
         out_features=None, out_indices=None, stage_names=None)

    def few(field, _device, **_kw):  # the whole surface asks for a card
        y = field(torch.rand(1, 500, 3))
        assert y.shape == (1, 500, 1) and torch.isfinite(y).all()
        return [(torch.zeros(3, 3).numpy(), torch.tensor([[0, 1, 2]]).numpy())]
    t.hierarchical_extract_geometry = few

    pipe = t.TripoSGPipeline.from_pretrained(os.path.join(home, "weights"), torch_dtype=torch.float32)
    steps = []
    out = pipe(image=Image.new("RGB", (900, 900), "white"), generator=torch.Generator().manual_seed(1), num_inference_steps=3,
               callback_on_step_end=lambda _p, i, _t, _k: steps.append(i) or {}).samples
    assert steps == [0, 1, 2] and len(out[0]) == 2, (steps, out)

    # On the card it works with half precision, and there everything has to be of the same kind.
    pipe = t.TripoSGPipeline.from_pretrained(os.path.join(home, "weights"), torch_dtype=torch.float16)
    pipe.to("cpu", torch.float16)
    for part in (pipe.vae, pipe.transformer, pipe.image_encoder_dinov2):
        kinds = {x.dtype for x in [*part.parameters(), *part.buffers()] if x.is_floating_point()}
        assert kinds == {torch.float16}, (type(part).__name__, kinds)
    print("OK")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        main(d)
