"""Shows a render as a picture: python peek.py <file.npy> <out.png> [exposure]"""
import sys

import numpy as np
from PIL import Image

a = np.load(sys.argv[1]).astype(np.float32) * float(sys.argv[3] if len(sys.argv) > 3 else 1)
a = 1 - np.exp(-a)
Image.fromarray((255 * np.clip(a, 0, 1) ** (1 / 2.2)).astype(np.uint8)).save(sys.argv[2])
