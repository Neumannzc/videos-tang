"""Host-only release identifier, shared by packaging checks and benchmarks."""
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[2]
VERSION = tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']

if __name__ == '__main__':
    print(VERSION)
