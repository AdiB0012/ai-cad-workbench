"""How long this computer takes for a fixed piece of the kernel's work (NF-03).

    python machine.py PROCESSES

As many processes as the app has geometry workers do the same work at once,
and the mean of their times is printed, in seconds. The work is that of a
part's rebuild: solids are cut and joined, checked and meshed. It asks the
kernel alone and none of the worker's code: when that gets slower, this does
not.
"""

import multiprocessing
import statistics
import sys
import time

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCylinder
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt

ROUNDS = 8
# When one process dies before all are ready, the others give up after this time.
READY_S = 60


def plate(length: float) -> None:
    """A plate with bosses and holes, checked and meshed."""
    solid = BRepPrimAPI_MakeBox(length, 60.0, 4.0).Shape()
    for n in range(12):
        at = gp_Ax2(gp_Pnt(10.0 + 14.0 * (n % 6), 15.0 + 30.0 * (n // 6), 0.0), gp_Dir(0.0, 0.0, 1.0))
        solid = BRepAlgoAPI_Fuse(solid, BRepPrimAPI_MakeCylinder(at, 5.0, 10.0).Shape()).Shape()
        solid = BRepAlgoAPI_Cut(solid, BRepPrimAPI_MakeCylinder(at, 1.6, 10.0).Shape()).Shape()
    assert BRepCheck_Analyzer(solid).IsValid()
    BRepMesh_IncrementalMesh(solid, 0.02, False, 0.1, False)


def work(together: "multiprocessing.synchronize.Barrier", took: "multiprocessing.Queue[float]") -> None:
    plate(99.0)  # The first one loads what the kernel needs.
    together.wait(READY_S)
    began = time.perf_counter()
    for n in range(ROUNDS):
        plate(100.0 + n)
    took.put(time.perf_counter() - began)


if __name__ == "__main__":
    count = int(sys.argv[1])
    together, took = multiprocessing.Barrier(count), multiprocessing.Queue()
    all_of_them = [multiprocessing.Process(target=work, args=(together, took)) for _ in range(count)]
    for one in all_of_them:
        one.start()
    for one in all_of_them:
        one.join()
    if any(one.exitcode for one in all_of_them):
        sys.exit(f"The processes ended with {[one.exitcode for one in all_of_them]}.")
    print(statistics.mean(took.get() for _ in all_of_them))
