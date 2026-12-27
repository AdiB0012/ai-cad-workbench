"""The sharp inside corners that a part's main load runs across (F-504).

A load crowds together where it turns a sharp corner, so a part breaks there
first. An inside corner is an edge where two faces meet in front of each
other, as a wall and the floor it stands on do. It counts as sharp when the
surface turns by more than a limit there, with nothing rounding it: a fillet
has no such edge, and a 45 degree chamfer turns by 45 degrees twice.

A load that runs along an edge does not turn there, so only the edges that
lie across the main load count, those more than `ALONG_DEG` from its axis.

Three kinds of corner are left out, since rounding them would spoil what they
are for: the bottom of a round hole, where the edge runs round its wall, any
corner of a feature whose size is a fit, such as a captive nut's pocket or a
dovetail, and the corners of a text's letters.
"""

from __future__ import annotations

import math
import re

import numpy as np

from acw_geometry.rebuild import Body
from acw_geometry.skin import Skin

# The axes of the model a load runs along, by the names the core gives them.
LOADS = {"X": (1.0, 0.0, 0.0), "Y": (0.0, 1.0, 0.0), "Z": (0.0, 0.0, 1.0)}
# The features whose size is a fit: their corners stay as they are.
FITTED = ("hole", "pin", "alignment_pin", "dovetail", "snap_fit", "split_joint")

# An edge closer than this to the load's axis, in degrees, runs along it.
ALONG_DEG = 45.0
# An angle counts as past its limit only by more than this, in degrees.
ANGLE_SLACK_DEG = 1e-6
# What lies less than this ahead of a face, in mm, is level with it.
TINY_MM = 1e-6


def sharp_corners(skin: Skin, load: tuple[float, float, float], max_turn_deg: float,
                  kept: set[int]) -> list[tuple[int, int]]:
    """Each two faces of `skin` that meet at a sharp inside corner across
    `load`, by their places in the skin, in order. Corners of the faces
    `kept` stay as they are."""
    side = np.arange(skin.across.size).reshape(-1, 3)
    t, k = np.nonzero(skin.across > side)
    other = skin.across[t, k]
    t2, k2 = other // 3, other % 3
    left_out = np.array([i in kept for i in range(len(skin.faces))], dtype=bool)
    f, g = skin.face_of[t], skin.face_of[t2]
    apart = (f != g) & ~left_out[f] & ~left_out[g]
    t, k, t2, k2, f, g = t[apart], k[apart], t2[apart], k2[apart], f[apart], g[apart]
    if not len(t):
        return []
    a, b = skin.corners[t, k], skin.corners[t, (k + 1) % 3]
    # The neighbour runs along the edge the other way round.
    c, d = skin.corners[t2, (k2 + 1) % 3], skin.corners[t2, k2]
    turn = np.minimum(_turn_deg(skin.normals[a], skin.normals[c]),
                      _turn_deg(skin.normals[b], skin.normals[d]))
    apex = skin.points[skin.corners[t2, (k2 + 2) % 3]]
    ahead = ((apex - skin.points[a]) * skin.normals[a]).sum(axis=1)
    edge = skin.points[b] - skin.points[a]
    length = np.sqrt((edge * edge).sum(axis=1))
    along = np.abs((edge * np.array(load)).sum(axis=1))
    bottom = _round_wall(skin, f, a, edge) | _round_wall(skin, g, c, edge)
    sharp = ((turn > max_turn_deg + ANGLE_SLACK_DEG) & (ahead > TINY_MM) & (length > TINY_MM) & ~bottom
             & (along < length * math.cos(math.radians(ALONG_DEG + ANGLE_SLACK_DEG))))
    return sorted({(int(min(p, q)), int(max(p, q))) for p, q in zip(f[sharp], g[sharp], strict=True)})


def rounded_off(bodies: list[Body], skin: Skin, fitted: set[str]) -> set[int]:
    """The faces of `skin` whose corners nobody rounds: a letter's, and those
    that a feature of `fitted` made."""
    return {i for i, held in enumerate(skin.faces)
            if held.juts_mm > 0.0
            or any(made_by(name) in fitted for name in bodies[held.body].names.names_of(held.face))}


def made_by(name: str) -> str:
    """The feature that first made the face `name`: a copy's name ends in the
    name of the face it copies (Appendix B, 5.1)."""
    return re.split(r"[\[.]", name.rsplit("/", 1)[-1], maxsplit=1)[0]


def _round_wall(skin: Skin, faces: np.ndarray, at: np.ndarray, edge: np.ndarray) -> np.ndarray:
    """Whether each `edge`, which starts at the point `at`, runs round the
    hole whose wall is its face of `faces`, so square to the hole."""
    hollow = np.array([face.hollow_d_mm > 0.0 for face in skin.faces], dtype=bool)
    return np.asarray(hollow[faces] & (np.abs((edge * skin.along[at]).sum(axis=1)) <= TINY_MM))


def _turn_deg(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """The angle between each two of the unit vectors `a` and `b`."""
    cross = np.cross(a, b)
    return np.asarray(np.degrees(np.arctan2(np.sqrt((cross * cross).sum(axis=1)), (a * b).sum(axis=1))))
