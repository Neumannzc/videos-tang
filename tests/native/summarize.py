"""Read and summarize the recorded acceptance results."""
import json
import statistics


def read(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line.startswith('{')]


def bounds(nums):
    return dict(median=round(statistics.median(nums),3),min=min(nums),max=max(nums),values=nums)
