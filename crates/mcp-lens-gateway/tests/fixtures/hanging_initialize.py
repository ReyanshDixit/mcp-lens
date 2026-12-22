import os
import pathlib
import sys

marker = pathlib.Path(sys.argv[1])
for line in sys.stdin:
    with marker.open("a", encoding="utf-8") as output:
        output.write(f"{os.getpid()}\n")
    for _ in sys.stdin:
        pass
