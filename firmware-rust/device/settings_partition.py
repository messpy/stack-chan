"""Generate a candidate partition CSV; never flash or modify the input.
Requires explicit offsets/sizes and actual flash capacity in bytes.
"""
import argparse
import csv
from pathlib import Path

def number(value):
    value = value.strip().lower()
    scale = 1024 if value.endswith("k") else 1048576 if value.endswith("m") else 1
    return int(value[:-1] if scale != 1 else value, 0) * scale

def generate(rows, capacity):
    if capacity <= 0 or capacity % 4096:
        raise ValueError("invalid flash capacity")
    ranges = [(0, 0x9000)]
    names = set()
    for row in rows:
        if len(row) not in (5, 6):
            raise ValueError("invalid partition row")
        name = row[0].strip()
        if not name or name in names or name == "scsettings":
            raise ValueError("duplicate or reserved partition name")
        names.add(name)
        start, size = number(row[3]), number(row[4])
        end = start + size
        if start < 0x9000 or start % 4096 or size <= 0 or size % 4096 or end > capacity:
            raise ValueError("invalid partition bounds")
        if any(start < b and a < end for a,b in ranges):
            raise ValueError("overlapping partition")
        ranges.append((start,end))
    # Use only trailing unallocated space, not holes between existing partitions.
    base = max(0x10000, max(b for _,b in ranges))
    if base + 8192 > capacity:
        raise ValueError("no trailing space for settings")
    return rows + [["scsettings","data","0x40",hex(base),"0x2000",""]]

def main():
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--capacity", required=True, type=number)
    args = p.parse_args()
    with args.source.open(newline="") as f:
        rows = [r for r in csv.reader(line for line in f if line.strip() and not line.lstrip().startswith("#"))]
    result = generate(rows,args.capacity)
    with args.output.open("x",newline="") as f:
        csv.writer(f).writerows(result)
    print("[INFO] Candidate CSV generated; no flash performed")

if __name__ == "__main__":
    try:
        main()
    except (ValueError,OSError) as e:
        raise SystemExit("[FATAL] STEP=partition REASON="+str(e))
