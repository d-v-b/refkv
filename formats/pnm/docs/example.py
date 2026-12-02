# /// script
# requires-python = ">=3.12"
# dependencies = ["refkv[zarr]>=0.2.0", "matplotlib"]
# ///
"""A PPM file of Pillow's tests: its color image and its three samples apart, zarrified without
copying it: refkv reads the file's header and presents its pixels as Zarr, each chunk a reference to the
file's own bytes, read only when plotted.

Run with `uv run formats/pnm/docs/example.py`; the figure is saved as pnm.png.
"""

import matplotlib.pyplot as plt
import numpy as np
import zarr

import refkv.zarr
from refkv.zarrify import zarrify

URL = "https://raw.githubusercontent.com/python-pillow/Pillow/2890840ffa893abcc66f678807e8e9d4014d4ba8/Tests/images/hopper.ppm"

root = zarr.open_group(refkv.zarr.store(zarrify(URL)), mode="r")
image = np.asarray(root.get_array("0")[...])  # [c, y, x]
fig, axes = plt.subplots(1, 4, figsize=(12, 3.4))
axes[0].imshow(np.moveaxis(image, 0, -1))
axes[0].set_title("color")
for ax, sample, channel in zip(axes[1:], image, root.attrs["ome"]["omero"]["channels"], strict=True):
    ax.imshow(sample, cmap="gray", vmin=0, vmax=255)
    ax.set_title(channel["label"])
for ax in axes:
    ax.axis("off")

fig.tight_layout()
fig.savefig("pnm.png", dpi=100)
plt.show()
